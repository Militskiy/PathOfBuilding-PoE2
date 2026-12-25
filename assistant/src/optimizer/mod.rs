//! Joint optimizer for owned copies, paid offers and ordinary socket plans.
//! Discovery, affordability, estimates and measured recommendations have
//! distinct outputs. SQLite and the source build are read-only throughout.
mod assessment;
pub mod fit;
mod groups;
pub mod inventory;
mod materials;
pub(crate) mod merit;
mod report;
mod selection;
use crate::{
    build::{self, Layout},
    engine::{self, worker::Worker},
    gear,
    item::Stats,
    plans::{self, Plan, filters},
    profiles,
    runes::Book,
    snapshots::{Origin, Snapshot},
    storage,
};
use anyhow::{Context, Result, ensure};
use assessment::{ContextData, ResultRow};
pub use materials::Sockets;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct Options {
    pub skill: Option<String>,
    pub finalists: usize,
    pub simulation_limit: usize,
    pub combination_limit: usize,
    pub exhaustive: bool,
    pub fresh_market: bool,
    pub use_cached_rates: bool,
    pub sockets: Option<Sockets>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            skill: None,
            finalists: 3,
            simulation_limit: 128,
            combination_limit: 100_000,
            exhaustive: false,
            fresh_market: false,
            use_cached_rates: false,
            sockets: None,
        }
    }
}
pub struct Request<'a> {
    pub db: &'a Connection,
    pub s: &'a Snapshot,
    pub plan: &'a Plan,
    pub book: &'a Book,
    pub options: &'a Options,
    pub at: i64,
}
fn verify_baseline(
    worker: &mut Worker,
    layout: &Layout,
    xml: &str,
    skill: Option<&str>,
) -> Result<engine::Stats> {
    let choice = skill
        .map(|name| layout.find(name))
        .transpose()?
        .or_else(|| layout.main_skill())
        .context("Choose an enabled primary skill")?;
    let xml = build::variant(
        xml,
        &Default::default(),
        Some(&format!("#{}", choice.group)),
        None,
    )?;
    let mut baseline = worker.calculate(vec![xml])?;
    let row = baseline.pop().context("No measured baseline")?;
    ensure!(
        row.level == layout.level
            && row.weapon_set == layout.weapon_set
            && row.skill == choice.name
            && (choice.skill_id.is_empty() || row.skill_id == choice.skill_id)
            && row.skill_disabled.is_none(),
        "PoB2 could not verify the active skill, level or weapon set"
    );
    Ok(row)
}
// Report compact examples separately from complete search coverage.
const DETAIL_LIMIT: usize = 1024;
#[derive(Default)]
struct Results {
    failed: usize,
    qualifying: usize,
    retained: usize,
    assessed: Vec<ResultRow>,
    errors: Vec<Value>,
    comparisons: Vec<Value>,
    excluded: BTreeMap<String, usize>,
}
impl Results {
    fn fail(&mut self, row: &ResultRow, kind: &str, error: String) {
        self.failed += 1;
        if self.errors.len() < DETAIL_LIMIT {
            self.errors.push(
                json!({"swaps":row.swaps,"runes":row.end.runes,"error":error,"error_kind":kind}),
            );
        }
        *self.excluded.entry(kind.into()).or_default() += 1;
    }
    fn add(&mut self, row: ResultRow, control: &ResultRow, ctx: &ContextData<'_>) {
        let layouts = ctx.opt.sockets.is_some();
        if report::qualifies(&row, control, layouts) {
            self.qualifying += 1;
        }
        for msg in &row.unmet {
            *self.excluded.entry(msg.clone()).or_default() += 1;
        }
        for k in row.fit.deficits.keys() {
            *self.excluded.entry(format!("below floor {k}")).or_default() += 1;
        }
        for k in &row.unverified_minimums {
            *self.excluded.entry(format!("unknown {k}")).or_default() += 1;
        }
        if row.score <= 0. {
            *self
                .excluded
                .entry("no positive improvement".into())
                .or_default() += 1;
        }
        if self.comparisons.len() < DETAIL_LIMIT {
            self.comparisons.push(json!({"swaps":row.swaps,"fit":row.fit,"delta":row.end.delta,"cost":row.cost.cost,
            "estimated_score":row.estimated_score,"verified":row.verified,"qualifies":row.qualifies,"unmet":row.unmet}));
        }
        self.assessed.push(row);
        if self.assessed.len() >= self.retained.saturating_mul(2).max(512) {
            report::retain_leaders(&mut self.assessed, control, ctx.opt.finalists, layouts);
            self.retained = self.assessed.len();
        }
    }
    fn batch(
        &mut self,
        ctx: &ContextData<'_>,
        control: &ResultRow,
        rows: Vec<ResultRow>,
        xml: &str,
        worker: Option<&mut Worker>,
    ) -> Result<()> {
        let Some(w) = worker else {
            for row in rows {
                self.add(row, control, ctx);
            }
            return Ok(());
        };
        let changes = rows
            .iter()
            .enumerate()
            .map(|(i, row)| gear::Scenario {
                key: i.to_string(),
                changes: row.raw.clone(),
            })
            .collect::<Vec<_>>();
        let batch = match gear::evaluate(xml, ctx.opt.skill.as_deref(), &changes, Some(w)) {
            Ok(v) => v,
            Err(e) => {
                for row in &rows {
                    self.fail(row, "simulation", e.to_string());
                }
                return Ok(());
            }
        };
        let actual = batch.actual.context("No equipped baseline")?;
        ensure!(
            batch.rows.len() == rows.len(),
            "Incomplete simulation batch"
        );
        for (mut row, measured) in rows.into_iter().zip(batch.rows) {
            if !measured.unmet.is_empty() && ctx.opt.sockets.is_none() {
                self.fail(&row, "requirement", measured.unmet.join(", "));
                continue;
            }
            if let Err(e) = ctx.apply(&mut row, Some(&measured), &actual) {
                self.fail(&row, "simulation", e.to_string());
                continue;
            }
            if ctx.opt.sockets.is_none() && !row.unmet.is_empty() {
                self.fail(&row, "requirement", row.unmet.join(", "));
                continue;
            }
            self.add(row, control, ctx);
        }
        Ok(())
    }
}
impl Request<'_> {
    pub fn run(&self, worker: Option<&mut Worker>) -> Result<Value> {
        Ok(self.evaluate(worker, false)?.view)
    }
    pub fn optimize(&self, worker: Option<&mut Worker>) -> Result<Value> {
        Ok(self.evaluate(worker, true)?.view)
    }
    fn evaluate(&self, mut worker: Option<&mut Worker>, both: bool) -> Result<report::Selection> {
        let Self {
            db,
            s,
            plan,
            book,
            options: opt,
            at,
        } = *self;
        ensure!(
            opt.finalists > 0 && opt.simulation_limit > 0 && opt.combination_limit > 0,
            "Use positive search limits"
        );
        ensure!(s.league == plan.league, "Wrong league for this plan");
        let layout = plans::check_slots(s, &plan.slots)?;
        let xml = s.current_xml()?;
        let (plan, paid) = plan.exclude_paid(db, s, at)?;
        let supply = materials::Supply::read(db, &plan, book, opt, layout.level, at)?;
        let mut pool = inventory::collect(db, s, &layout, &plan, &supply.budget, at)?;
        let groups = groups::Groups::new(s, &layout, &plan.slots, &mut pool, book, &supply, opt)?;
        let incomplete = assessment::unresolved(
            db,
            s,
            &layout,
            &groups
                .all
                .iter()
                .map(|g| g.slot.clone())
                .collect::<Vec<_>>(),
        )?;
        let mut warnings = s.warnings();
        warnings.extend(supply.warnings.clone());
        if let Some(info) = &supply.budget.cached {
            warnings.extend(info.snapshot.warnings.clone());
        }
        if s.body.origin == Origin::Manual || !incomplete.is_empty() {
            warnings.push(
                "Resolve incomplete or conflicting gear before measuring a recommendation.".into(),
            );
            worker = None;
        }
        let measured = if let Some(w) = worker.as_deref_mut() {
            Some(verify_baseline(w, &layout, &xml, opt.skill.as_deref())?)
        } else {
            None
        };
        let profile = profiles::profile(db, s)?;
        let mut baseline = measured.as_ref().map_or_else(
            || fit::project(&profile.baseline, &Stats::new()),
            |m| m.values.clone(),
        );
        baseline.insert("level".into(), f64::from(layout.level));
        let mut protect = BTreeSet::new();
        if let Some(cfg) = &opt.sockets {
            protect = cfg.protect_effect.clone();
            if cfg.no_speed_loss {
                protect.insert("speed".into());
            }
            for k in &protect {
                ensure!(
                    baseline.contains_key(k) || crate::item::field(k),
                    "Unknown protected effect {k}"
                );
                if !baseline.contains_key(k) {
                    warnings.push(format!(
                        "Protecting the recognized {k} rolls because the total is unknown."
                    ));
                }
            }
        }
        let simulated = measured.is_some();
        if simulated {
            warnings.retain(|v| !v.starts_with("Stats only."))
        } else {
            warnings.push(
                "Item estimates only. Confirm final requirements and interactions in PoB2.".into(),
            );
        }
        let requirements = assessment::requirements(&layout);
        let ctx = ContextData {
            opt,
            layout,
            book,
            groups,
            supply,
            baseline,
            profile,
            measured,
            requirements,
            unresolved: incomplete,
            protect,
        };
        let mut control = ctx.bind(&vec![0; ctx.groups.all.len()])?;
        if let Some(actual) = &ctx.measured {
            ctx.apply(&mut control, None, actual)?;
        }
        let mut results = Results::default();
        let scan = selection::Scan::run(&ctx, |rows| {
            results.batch(&ctx, &control, rows, &xml, worker.as_deref_mut())
        })?;
        let budget = &ctx.supply.budget;
        let links = plan.links(s, &[], at)?;
        let layouts = opt.sockets.is_some();
        let mut best = report::recommendations(
            &results.assessed,
            &control,
            &links,
            opt.finalists,
            layouts,
            results.qualifying,
        );
        let omitted = scan.affordable - scan.selected;
        let unexamined = scan.possible.saturating_sub(scan.scanned);
        let failed = results.failed;
        let bounded = omitted > 0 || unexamined > 0 || !ctx.groups.truncated.is_empty();
        let complete = !bounded && failed == 0;
        if !complete {
            warnings.push("Some alternatives failed or were outside the search limits. A better result may remain untested.".into());
        }
        let attempted = if simulated { scan.selected } else { 0 };
        let coverage = json!({"mode":if bounded{"bounded"}else{"exhaustive"},"complete":complete,
            "attempted":attempted,"failed":failed,"verified":attempted.saturating_sub(failed),"omitted":omitted,
            "comparisons_omitted":omitted,"details_omitted":scan.selected-failed-results.comparisons.len(),
            "error_details_omitted":failed-results.errors.len(),"details_limit":DETAIL_LIMIT,"examined":scan.scanned+usize::from(layouts),
            "affordable":scan.affordable+usize::from(layouts),"unexamined_tuples":unexamined,"unexamined":unexamined,
            "truncated_layouts":ctx.groups.truncated,"simulation_limit":(!opt.exhaustive).then_some(opt.simulation_limit),
            "combination_limit":(!opt.exhaustive).then_some(opt.combination_limit),
            "uncertainty":(!complete).then_some("A better swap may be untested.")});
        let mut rejected = scan.excluded;
        for (k, v) in results.excluded {
            *rejected.entry(k).or_default() += v;
        }
        let mut out = json!({"snapshot":storage::timestamp(s.synced),"skill":ctx.measured.as_ref().map(|m|m.skill.clone()).or_else(||opt.skill.clone()),
            "mode":match (simulated,layouts){(true,true)=>"PoB2",(true,false)=>"PoB2 shortlist",(false,true)=>"estimates",_=>"weighted item estimates"},
            "coverage":coverage,"warnings":warnings,"conflicts":s.conflicts,"incomplete":ctx.unresolved,
            "unavailable":pool.unavailable,"exclusions":rejected,"purchased_offers":paid,"errors":results.errors,
            "balance_source":budget.resolved.balance_source.as_deref().unwrap_or("supplied"),"spendable":budget.left,"unconfirmed":budget.unconfirmed,"unit":budget.unit,
            "cap":budget.limit,"rates_at":budget.resolved.rates_at,"rates_stale":budget.stale,"missing_rates":budget.missing(),
            "shortfalls":scan.short.iter().map(|(_,v)|v).collect::<Vec<_>>(),"combinations":scan.examined,"shortlisted":scan.selected,
            "scored":scan.scored,"simulated":attempted.saturating_sub(failed),"comparisons":results.comparisons,"offer_links":links,
            "slots":ctx.groups.all.iter().map(|g|&g.slot).collect::<Vec<_>>(),"equipped":{"totals":ctx.baseline,"source":if simulated{"PoB2"}else{"manual baseline"}},
            "minimums":ctx.floors(&ctx.baseline),"freshness":profiles::freshness(db,s,at)?,"linked_build":"cached"});
        if let Some(info) = &budget.cached {
            out["rate_info"] = json!(info);
        }
        out.as_object_mut()
            .unwrap()
            .extend(pool.info.as_object().unwrap().clone());
        if let Value::Object(entries) = best.view.take() {
            out.as_object_mut().unwrap().extend(entries)
        }
        if layouts {
            out["sockets"] = json!(ctx.groups.sockets);
            out["materials"] = ctx.supply.info.clone();
            out["rune_source"] = book.source.clone();
            out["missing_materials"] = json!(scan.missing);
        } else {
            out["sockets"] = json!("ignored on both sides of each compared slot");
        }
        if both {
            let gear_options = Options {
                sockets: None,
                ..opt.clone()
            };
            let mut same = self.plan.clone();
            same.budget = budget.resolved.clone();
            let gear = Request {
                options: &gear_options,
                plan: &same,
                ..*self
            }
            .evaluate(worker, false)?;
            best.ids.extend(gear.ids);
            out["gear_rank"] = gear.view;
        }
        let searches = filters::searches(s, &plan, budget)?;
        best.view = out;
        report::finish(&mut best, &plan, s, &searches, at, opt.fresh_market)?;
        Ok(best)
    }
}
