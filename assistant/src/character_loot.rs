//! Character-specific advice. Read the one input batch up front, calculate
//! without a write lock, then save only new versions in a short transaction.
use crate::{
    build::Layout,
    engine::Runtime,
    gear,
    input::HistoryReader,
    item::Item,
    loot::{self, Action, Assessment, Drop, Options, Source, history},
    optimizer::fit,
    profiles, purchases,
    snapshots::{self, Origin, Snapshot},
    storage,
};
use anyhow::{Context, Result, ensure};
use rusqlite::TransactionBehavior;
use serde_json::{Value, json};
use std::path::Path;

pub struct Check<'a> {
    pub saved: &'a Snapshot,
    pub options: &'a Options,
    pub skill: Option<&'a str>,
    pub estimates: bool,
}
impl Check<'_> {
    pub fn run(
        &self,
        home: &Path,
        source: Source,
        reader: &mut dyn HistoryReader,
        at: i64,
    ) -> Result<(loot::Run, Value)> {
        let opt = self.options;
        let s = self.saved;
        ensure!(
            opt.owner == s.name && opt.league.as_ref() == Some(&s.league),
            "Character or league changed"
        );
        opt.validate(&source)?;
        let from_history = matches!(source, Source::History);
        let mut read = opt.clone();
        read.incremental |= from_history && opt.writes() && !opt.full_history;
        read.record = false;
        let mut run = loot::run(home, &read, source, reader, at)?;
        let db = storage::open(home, false)?;
        let layout = Layout::from_xml(&s.current_xml()?)?;
        let equipped = layout
            .gear
            .values()
            .filter_map(|raw| Item::parse(raw).ok())
            .collect::<Vec<_>>();
        let receipts = purchases::receipts(&db, s, at)?;
        let profile = profiles::profile(&db, s)?;
        let rules = storage::rules(&db)?;
        let catalog = crate::catalog::LootIndex::new(home);
        drop(db);
        let mut warning = None;
        let local = || gear::compare(s, &run, self.skill, None);
        let compared = if self.estimates
            || s.body.origin == Origin::Manual
            || !run.table.iter().any(|d| d.item.is_some())
        {
            local()?
        } else {
            match Runtime::default().run(home, |w| gear::compare(s, &run, self.skill, Some(w))) {
                Ok(v) => v,
                Err(err) => {
                    warning = Some(format!("Simulation unavailable. {err}"));
                    local()?
                }
            }
        };
        run.mode = if warning.is_some() {
            "review"
        } else if compared.batch.actual.is_some() {
            "PoB2"
        } else {
            "estimates"
        }
        .into();
        let mut rows = vec![Vec::new(); run.table.len()];
        for (i, row) in compared.origins.iter().zip(&compared.batch.rows) {
            rows[*i].push(row);
        }
        for (d, group) in run.table.iter_mut().zip(rows) {
            let Some(item) = d.item.as_deref() else {
                continue;
            };
            let caution = if equipped
                .iter()
                .any(|x| x.name == item.name && x.base == item.base)
            {
                Some("Matches equipped gear by name and base.".to_owned())
            } else if let Some(receipt) = receipts.iter().find(|r| {
                r.status != purchases::Status::Unavailable && r.aliases.contains(&d.fingerprint)
            }) {
                Some(format!(
                    "Already tracked as purchase {}.",
                    receipt.purchase_id
                ))
            } else if !s.conflicts.is_empty() {
                Some("Resolve conflicting gear before comparing.".to_owned())
            } else if item.requirements.level > layout.level {
                Some("Check the required level.".to_owned())
            } else {
                warning.clone()
            };
            let mut advice = Assessment {
                basis: run.mode.clone(),
                snapshot: s.synced,
                revision: s.revision,
                comparisons: Default::default(),
                slot_errors: Default::default(),
                slot: None,
                score: None,
                dps_pct: None,
            };
            let mut best = None;
            let mut best_delta = None;
            for row in group {
                let Some(slot) = row.slots.first() else {
                    continue;
                };
                if !row.usable() {
                    advice.slot_errors.insert(
                        slot.clone(),
                        row.excluded.clone().unwrap_or_else(|| row.unmet.join(", ")),
                    );
                    continue;
                }
                if row.after.is_none() && slot.starts_with("Weapon ") {
                    advice
                        .slot_errors
                        .insert(slot.clone(), "Weapon changes require a calculator.".into());
                    continue;
                }
                let result = match metrics(&profile, row) {
                    Ok(result) => result,
                    Err(e) => {
                        advice.slot_errors.insert(slot.clone(), e.to_string());
                        continue;
                    }
                };
                let gain = result.score > 0. || result.dps_pct.is_some_and(|p| p >= 3.);
                let safe = result.deficits.is_empty() && result.unknown_minimums.is_empty();
                let rank = (gain, safe, result.score, result.dps_pct.unwrap_or_default());
                if best.is_none_or(|old| rank > old) {
                    best = Some(rank);
                    advice.slot = Some(slot.clone());
                    best_delta = Some(if row.after.is_some() {
                        &row.delta
                    } else {
                        &row.added
                    });
                    advice.score = Some(result.score);
                    advice.dps_pct = result.dps_pct;
                }
                advice.comparisons.insert(slot.clone(),json!({
                    "score":result.score,"dps_pct":result.dps_pct,"fit":result,"item_delta":row.added,
                    "delta":if row.after.is_some(){&row.delta}else{&row.added},"losses":row.lost,
                    "warnings":row.warnings,"basis":advice.basis
                }));
            }
            if advice.comparisons.is_empty() {
                advice.basis = "substats".into()
            }
            if let Some(delta) = best_delta
                && d.crafting.as_ref().is_some_and(|c| c.status == "open")
                && let Ok(Some(index)) = catalog.connection()
                && let Ok(craft) =
                    crate::craft::assess(item, Some(index), &d.substats, &rules, Some(delta))
            {
                d.crafting = Some(Box::new(craft));
            }
            d.assessment = Some(Box::new(advice));
            decide(d, best.map(|(gain, safe, _, _)| (gain, safe)), caution);
        }
        if opt.writes() && !run.table.is_empty() {
            let mut db = storage::open(home, true)?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current = snapshots::require(&tx, &s.league, &s.name)?;
            ensure!(
                current.revision == s.revision,
                "Build changed during the comparison. Retry before recording."
            );
            let mut order = run
                .table
                .iter_mut()
                .filter(|d| d.item.is_some() && d.loot_id.is_none())
                .collect::<Vec<_>>();
            order.sort_by_key(|d| d.indices[0]);
            if from_history {
                order.reverse()
            }
            for d in order {
                let existing = history::find(&tx, &s.league, &s.name, &d.fingerprint)?;
                d.possible_previous_ids = history::earlier(
                    &tx,
                    &s.league,
                    &s.name,
                    d.item.as_deref().context("Missing equipment")?,
                    existing,
                )?;
                d.guard_version();
                d.loot_id = Some(match existing {
                    Some(id) => id,
                    None => {
                        run.recorded += 1;
                        history::insert(&tx, &s.league, &s.name, d)?
                    }
                });
            }
            storage::touch(&tx, &s.league, at)?;
            tx.commit()?;
        }
        let info = json!({"snapshot":s.synced,"revision":s.revision,"conflicts":s.conflicts,
            "sockets":"ignored on both sides of each compared slot","preference":opt.prefer,
            "skill":compared.batch.actual.as_ref().map(|a|a.skill.as_str()).or(self.skill),
            "provenance":compared.batch.actual.as_ref().and_then(|v|v.provenance.as_ref()),
            "warning":warning,"mechanic_notes":compared.batch.warnings});
        Ok((loot::summarize(run, opt)?, info))
    }
}
pub fn metrics(profile: &profiles::Profile, row: &gear::ResultRow) -> Result<fit::Fit> {
    let estimate;
    let totals = if let Some(after) = &row.after {
        &after.values
    } else {
        estimate = fit::project(&profile.baseline, &row.added);
        &estimate
    };
    fit::evaluate_comparison(
        profile,
        &row.added,
        row.before.as_ref().zip(row.after.as_ref()),
        totals,
        &profile.minimums,
        row.comparable_dps,
    )
}
fn decide(d: &mut Drop, best: Option<(bool, bool)>, caution: Option<String>) {
    let protected = d
        .item
        .as_ref()
        .is_some_and(|item| !item.restricted.is_empty() || item.special)
        || d.tracked;
    if protected {
        return;
    }
    if let Some(why) = caution {
        if matches!(d.action, Action::Keep | Action::Sell) {
            d.warnings.push(why);
        } else {
            d.reason = why;
            d.action = Action::Review;
        }
    } else if let Some((true, true)) = best {
        d.action = Action::Keep;
        d.reason = "Potential upgrade. Check losses before equipping.".into();
    } else if !matches!(d.action, Action::Keep | Action::Sell | Action::Hold) {
        if let Some((true, false)) = best {
            d.action = Action::Review;
            d.reason = "Promising, but a build minimum is unmet or unknown.".into();
        } else if d
            .assessment
            .as_ref()
            .is_some_and(|a| !a.slot_errors.is_empty())
        {
            d.action = Action::Review;
            d.reason = "A slot could not be verified. Check requirements.".into();
        }
    }
}
