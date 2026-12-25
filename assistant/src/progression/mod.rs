//! Greedy, bounded level planning. A proposal remains provisional until
//! its complete build passes a final projection against a level-only control.
mod choices;
mod measure;
mod project;
mod verify;
use crate::{
    build::{self, Layout},
    engine::{
        progression::{Discovery, Reading},
        worker::Worker,
    },
    money::{self, Amounts},
    plans::{
        self, Plan,
        budget::{Budget, Cost},
    },
    profiles::{self, Profile},
    snapshots::{Origin, Snapshot},
    stash,
};
use anyhow::{Context, Result, ensure};
pub use choices::Choices;
use choices::{Change, Step};
use measure::{Session, State, Trial};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Options {
    pub target: u32,
    pub unspent: u32,
    pub sockets: Option<usize>,
    pub per_kind: usize,
    pub actions: usize,
    pub choices: Choices,
    pub skill: Option<String>,
}
impl Options {
    fn validate(&self, level: u32) -> Result<()> {
        ensure!(
            (1..self.target).contains(&level) && self.target <= 100,
            "Supply a higher --to-level up to 100"
        );
        ensure!(
            self.unspent < level,
            "Unspent ordinary points cannot exceed level minus one"
        );
        ensure!(
            self.sockets.is_none_or(|v| v <= 5),
            "Supply a total of 0 to 5 confirmed support sockets"
        );
        ensure!(
            (1..=128).contains(&self.per_kind) && (1..=64).contains(&self.actions),
            "Use 1 to 128 choices per kind and 1 to 64 actions"
        );
        self.choices.validate()
    }
}
pub struct Request<'a> {
    pub db: &'a Connection,
    pub s: &'a Snapshot,
    pub plan: &'a Plan,
    pub options: &'a Options,
    pub at: i64,
}
struct Timeline<'a> {
    options: &'a Options,
    layout: Layout,
    budget: Budget,
    profile: Profile,
    base: Value,
}
impl Request<'_> {
    pub fn run(&self, worker: Option<&mut Worker>) -> Result<Value> {
        let s = self.s;
        let opt = self.options;
        let (plan, paid) = self.plan.exclude_paid(self.db, s, self.at)?;
        ensure!(plan.league == s.league, "Wrong plan league");
        let raw = s.current_xml()?;
        let original = plans::check_slots(s, &plan.slots)?;
        opt.validate(original.level)?;
        let xml = build::variant(
            &raw,
            &Default::default(),
            opt.skill.as_deref(),
            Some(original.level),
        )?;
        let layout = Layout::from_xml(&xml)?;
        let profile = profiles::profile(self.db, s)?;
        let budget = plan.budget.resolve(self.db, &s.league, self.at)?;
        let gear = choices::gear(self.db, s, &layout, &plan, self.at)?;
        let main = layout.main_skill();
        let mut warnings = vec![];
        let level_conflict = if let Some(level) = s.level_report.as_ref().filter(|v| v.conflict) {
            Some(json!({"reported":level.level,"imported":Layout::from_xml(&s.body.xml)?.level}))
        } else {
            None
        };
        if !s.conflicts.is_empty() || level_conflict.is_some() {
            warnings.push("Resolve the reported level or gear conflict before planning.")
        }
        if s.body.origin == Origin::Manual {
            warnings.push("Sync a complete character to verify this plan.")
        }
        if main.is_none() {
            warnings.push("Select an enabled main skill first.")
        }
        let earned = opt.target - layout.level;
        let tracked = if budget.resolved.balance_source.as_deref() == Some("stash") {
            stash::wallet(self.db, &s.league, None, false)?
                .records
                .into_iter()
                .filter(|v| budget.left.contains_key(&v.code))
                .collect()
        } else {
            vec![]
        };
        let base = json!({
            "character":s.name,"league":s.league,"snapshot":s.synced,"revision":s.revision,
            "from_level":layout.level,"to_level":opt.target,"skill":main.map(|m|&m.name),"primary":main,
            "weapon_set":layout.weapon_set,"slots":plan.slots,"profile":profile,
            "conflicts":s.conflicts,"level_conflict":level_conflict,"mode":"estimates","warnings":warnings,"already_purchased":paid,
            "budget":{"unit":budget.unit,"spendable":budget.left,"cap":budget.limit,"spent":0,"reserve":plan.budget.reserve,
                "source":budget.resolved.balance_source.as_deref().unwrap_or("supplied"),"rates_at":budget.resolved.rates_at,
                "rates_stale":budget.stale,"missing_balances":budget.unconfirmed,"observations":tracked},
            "points":{"earned":earned,"unspent":opt.unspent,"used":0,"left":earned+opt.unspent},
            "support_sockets":opt.sockets,"actions":[],"suggestions":[],"excluded":[],
            "coverage":{"listings":plan.listings.len(),"deferred":0,"per_kind":opt.per_kind,"builds":0,"max_actions":opt.actions}
        });
        let mut timeline = Timeline {
            options: opt,
            layout,
            budget,
            profile,
            base,
        };
        if warnings.is_empty()
            && let Some(worker) = worker
        {
            match timeline.measured(worker, xml, gear.clone()) {
                Ok(report) => return Ok(report),
                Err(err) => push(
                    &mut timeline.base,
                    "warnings",
                    json!(format!(
                        "Plan verification failed. {err}. No spend or allocation is proposed."
                    )),
                ),
            }
        }
        timeline.offline(gear)
    }
}
fn push(report: &mut Value, key: &str, row: Value) {
    report[key].as_array_mut().unwrap().push(row)
}
fn sort(rows: &mut Value) {
    rows.as_array_mut()
        .unwrap()
        .sort_by_key(|r| r["at_level"].as_u64().unwrap_or_default())
}
fn reject(report: &mut Value, mut row: Value, reason: &str) {
    row["reason"] = json!(reason);
    row["confidence"] = json!("excluded");
    push(report, "excluded", row)
}
fn suggest(report: &mut Value, mut t: Trial, reason: &str) {
    if let Some(issue) = t.issue {
        reject(report, t.row, &issue);
        return;
    }
    t.row["confidence"] = json!(if t.next.is_some() {
        "conditional"
    } else {
        "unverified"
    });
    t.row["reason"] = json!(t.condition.unwrap_or_else(|| reason.to_owned()));
    push(report, "suggestions", t.row);
}
impl Timeline<'_> {
    fn points(&self) -> u32 {
        self.options.target - self.layout.level + self.options.unspent
    }
    fn level(&self, step: &Step, now: u32) -> u32 {
        now.max(step.level())
            .max(self.layout.level + step.points().saturating_sub(self.options.unspent))
    }
    fn check(
        &self,
        step: &Step,
        spent: &Amounts,
        row: &mut Value,
        current: Option<&Reading>,
    ) -> Result<Cost> {
        if let Some(reason) = &step.issue {
            anyhow::bail!("{reason}")
        }
        ensure!(
            step.level() <= self.options.target,
            "Requires level {}",
            step.level()
        );
        ensure!(
            step.points() <= self.points(),
            "Requires more ordinary passive points than available at the target"
        );
        if let Change::Support(support) = &step.change {
            let count = current
                .map(|r| r.progress.support_count)
                .or_else(|| self.layout.main_skill().map(|m| m.supports.len()))
                .unwrap_or_default();
            ensure!(
                count < self.options.sockets.unwrap_or(5),
                "No free support socket on the selected skill"
            );
            if let (Some(s), Some(current)) = (support, current) {
                ensure!(
                    !s.families
                        .keys()
                        .any(|k| current.progress.families.contains_key(k)),
                    "Already has a support in that family"
                );
            }
        }
        let mut basket = spent.clone();
        if let Some(price) = &step.price {
            money::add(&mut basket, price)?
        }
        self.budget.check(&basket).map_err(|e| {
            row["short_by"] = json!(e.short_by);
            row["missing"] = json!(e.short);
            anyhow::anyhow!(e.reason)
        })
    }
    fn offline(self, mut steps: Vec<Step>) -> Result<Value> {
        let mut report = self.base.clone();
        push(
            &mut report,
            "warnings",
            json!(
                "Independent checks only. Verify requirements, paths and support compatibility in PoB2."
            ),
        );
        steps.extend(choices::extra(
            &self.options.choices,
            None,
            self.layout.main_skill(),
            self.options.target,
        )?);
        for (kind, message) in [
            ("gear", "Check owned gear or select a saved plan."),
            ("gem", "Check the next base gem level and requirements."),
            (
                "support",
                "Confirm unlocked sockets and compatible supports.",
            ),
            (
                "passive",
                "Verify a connected path and available ordinary points.",
            ),
        ] {
            if !steps.iter().any(|s| s.kind() == kind) {
                report["checks"][kind] = json!(message)
            }
        }
        for step in steps {
            let level = self.level(&step, self.layout.level);
            let mut row = step.describe(&self.budget, level);
            if let Err(e) = self.check(&step, &Amounts::new(), &mut row, None) {
                reject(&mut report, row, &e.to_string());
                continue;
            }
            row["confidence"] = json!("unverified");
            row["level_unverified"] = json!(step.level() == 0);
            row["reason"] = json!(
                "Check requirements, ownership and price with the calculator before choosing this step."
            );
            row["expected_gains"] = if step.estimate.is_empty() {
                Value::Null
            } else {
                json!(step.estimate)
            };
            push(&mut report, "suggestions", row)
        }
        sort(&mut report["suggestions"]);
        Ok(report)
    }
    fn shortlist(&self, report: &mut Value, steps: Vec<Step>) -> Vec<Step> {
        let mut pending = Vec::new();
        for step in steps {
            let mut row = step.describe(&self.budget, self.level(&step, self.layout.level));
            if let Err(err) = self.check(&step, &Amounts::new(), &mut row, None) {
                reject(report, row, &err.to_string());
                continue;
            }
            pending.push(step)
        }
        let order = |s: &Step| {
            s.price
                .as_ref()
                .map_or(2, |p| if p.is_empty() { 0 } else { 1 })
        };
        pending.sort_by(|a, b| {
            order(a).cmp(&order(b)).then_with(|| {
                self.profile
                    .score(&b.estimate, false)
                    .total_cmp(&self.profile.score(&a.estimate, false))
            })
        });
        let mut counts = BTreeMap::<_, usize>::new();
        let eligible = pending.len();
        pending.retain(|step| {
            let n = counts.entry(step.kind()).or_default();
            *n += 1;
            *n <= self.options.per_kind
        });
        let omitted = eligible - pending.len();
        report["coverage"]["eligible"] = json!(counts);
        report["coverage"]["shortlisted"] = json!(pending.len());
        report["coverage"]["omitted"] = json!(omitted);
        if omitted > 0 {
            push(
                report,
                "warnings",
                json!("Some options were outside the per-kind shortlist. A better step may exist."),
            )
        }
        pending
    }
    fn trial(
        &self,
        step: Step,
        state: &State,
        spent: &Amounts,
        report: &mut Value,
    ) -> Option<Trial> {
        let level = self.level(&step, state.read.stats.level);
        let mut row = step.describe(&self.budget, level);
        let cost = match self.check(&step, spent, &mut row, Some(&state.read)) {
            Ok(cost) => cost,
            Err(e) => {
                reject(report, row, &e.to_string());
                return None;
            }
        };
        let condition = if step.stale {
            Some("Recheck the stale or undated seller ask.")
        } else if step.kind() == "support" && self.options.sockets.is_none() {
            Some("Confirm the total unlocked support sockets first.")
        } else if step.price.is_none() {
            Some("Supply a price or confirm ownership.")
        } else if self.budget.stale
            && (!cost.exchange_needed.is_empty()
                || cost.prices.keys().any(|k| *k != self.budget.unit))
        {
            Some("Confirm current exchange rates first.")
        } else {
            None
        };
        Some(Trial::new(step, level, row, condition.map(str::to_owned)))
    }
    fn sequence(
        &self,
        session: &mut Session<'_>,
        mut state: State,
        mut pending: Vec<Step>,
        report: &mut Value,
    ) -> Result<State> {
        let mut basket = Amounts::new();
        let mut count = 0;
        let mut used = 0;
        while !pending.is_empty() {
            let mut trials = pending
                .into_iter()
                .filter_map(|s| self.trial(s, &state, &basket, report))
                .collect::<Vec<_>>();
            if trials.is_empty() {
                break;
            }
            if count >= self.options.actions {
                report["coverage"]["deferred"] = json!(trials.len());
                push(
                    report,
                    "warnings",
                    json!("Action limit reached. Later choices have not been verified together."),
                );
                for trial in trials {
                    suggest(report, trial, "Action limit reached.")
                }
                break;
            }
            session.measure(
                trials
                    .iter_mut()
                    .filter(|t| t.condition.is_none())
                    .collect(),
                &state,
                &self.profile,
                self.options.target,
            )?;
            let amount = |t: &Trial| {
                t.step
                    .price
                    .as_ref()
                    .and_then(|price| self.budget.quote(price))
                    .unwrap_or_default()
            };
            let best = trials
                .iter()
                .enumerate()
                .filter(|(_, t)| t.issue.is_none() && t.condition.is_none() && t.score > 0.)
                .min_by(|(_, a), (_, b)| {
                    a.level
                        .cmp(&b.level)
                        .then_with(|| amount(b).is_zero().cmp(&amount(a).is_zero()))
                        .then_with(|| b.score.total_cmp(&a.score))
                        .then_with(|| amount(a).cmp(&amount(b)))
                        .then_with(|| a.step.name.cmp(&b.step.name))
                })
                .map(|(i, _)| i);
            let Some(index) = best else {
                session.measure(
                    trials
                        .iter_mut()
                        .filter(|t| t.condition.is_some())
                        .collect(),
                    &state,
                    &self.profile,
                    self.options.target,
                )?;
                for trial in trials {
                    suggest(
                        report,
                        trial,
                        "No positive measured gain under the selected profile.",
                    )
                }
                break;
            };
            let mut chosen = trials.remove(index);
            let step = chosen.step;
            count += 1;
            used += step.points();
            money::add(
                &mut basket,
                step.price
                    .as_ref()
                    .context("Unknown price for chosen action")?,
            )?;
            let total = self.budget.check(&basket)?;
            chosen.row["order"] = json!(count);
            chosen.row["total_cost"] = json!(total.cost);
            chosen.row["action"] = json!(match step.kind() {
                "gear" if amount_is_free(&step) => "Equip",
                "gear" => "Recheck ask and equip",
                "gem" => "Upgrade",
                "support" => "Socket",
                _ => "Allocate in path order",
            });
            if let Some(gap) = chosen.row["mana_above_regen_per_second"].as_f64()
                && gap > 0.
            {
                push(
                    report,
                    "warnings",
                    json!(format!(
                        "After step {count}, sustained use costs {gap} more mana per second than regeneration supplies. Check leech and uptime."
                    )),
                );
            }
            push(report, "actions", chosen.row);
            state = chosen.next.context("Missing projected state")?;
            pending = vec![];
            for t in trials {
                if step.conflicts(&t.step) {
                    suggest(
                        report,
                        t,
                        &format!("Alternative to step {count}. Do not add both."),
                    )
                } else {
                    pending.push(t.step)
                }
            }
        }
        let total = self.budget.check(&basket)?;
        report["points"]["used"] = json!(used);
        report["points"]["left"] = json!(self.points() - used);
        report["budget"]["spent"] = json!(total.cost);
        report["budget"]["remaining"] = json!(total.remaining);
        report["budget"]["prices"] = json!(total.prices);
        report["budget"]["exchange_needed"] = json!(total.exchange_needed);
        report["budget"]["balances_after"] = json!(total.balances_after);
        Ok(state)
    }
    fn measured(&self, worker: &mut Worker, xml: String, mut steps: Vec<Step>) -> Result<Value> {
        let mut report = self.base.clone();
        let opt = self.options;
        let radius = self.points().min(10);
        let nodes = opt
            .choices
            .passives
            .iter()
            .flatten()
            .map(|n| n.id)
            .collect();
        let mut session = Session::new(worker);
        let initial = session.discover(&xml, Discovery { radius, nodes })?;
        let target_xml = project::level(&xml, opt.target)?;
        let target = session.read(&target_xml)?;
        verify::validate(&initial, &self.layout)?;
        verify::validate(&target, &Layout::from_xml(&target_xml)?)?;
        verify::consistent(&initial, &target, None)?;
        if initial.stats.stat("dps").unwrap_or_default() <= 0. {
            push(
                &mut report,
                "warnings",
                json!("No positive DPS baseline. Choose an enabled attack or spell."),
            )
        }
        if initial.progress.gem_id.is_none() {
            push(
                &mut report,
                "warnings",
                json!("No ordinary active primary gem in this group."),
            )
        }
        steps.extend(choices::extra(
            &opt.choices,
            Some(&initial),
            self.layout.main_skill(),
            opt.target,
        )?);
        let choices = self.shortlist(&mut report, steps);
        let last = self.sequence(
            &mut session,
            State {
                xml,
                read: initial.clone(),
            },
            choices,
            &mut report,
        )?;
        let planned = project::level(&last.xml, opt.target)?;
        let final_ = session.verify_final(&planned)?;
        verify::validate(&final_, &Layout::from_xml(&planned)?)?;
        verify::consistent(&last.read, &final_, None)?;
        if report["actions"].as_array().is_some_and(|a| !a.is_empty()) {
            for (key, n) in &self.profile.minimums {
                ensure!(
                    final_.stats.stat(key) >= Some(*n),
                    "Unable to verify the final minimum for {key}"
                )
            }
        }
        report["mode"] = json!("PoB2");
        report["equipped"] = verify::facts(&initial.stats);
        report["level_only"] = verify::facts(&target.stats);
        report["final"] = verify::facts(&final_.stats);
        report["level_gain"] = json!(verify::changes(&initial.stats, &target.stats));
        report["action_gain"] = json!(verify::changes(&target.stats, &final_.stats));
        report["coverage"]["builds"] = json!(session.builds);
        report["coverage"]["independent_controls"] = json!(session.controls);
        report["coverage"]["passive_radius"] = json!(radius);
        report["coverage"]["paths"] = json!(initial.progress.paths.len());
        report["coverage"]["compatible_supports"] = json!(initial.progress.supports.len());
        sort(&mut report["suggestions"]);
        Ok(report)
    }
}
fn amount_is_free(step: &Step) -> bool {
    step.price.as_ref().is_some_and(|p| p.is_empty())
}
