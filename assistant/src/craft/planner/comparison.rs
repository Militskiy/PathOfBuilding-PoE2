//! Optional character impact. Compare only explicitly requested copies. No
//! calculator result is an input to reachability, probabilities or the ledger.
use super::{
    Cancel, Item, Line, Phase, Rarity, Report, Status, library, ranges, render, socket_effect,
};
use crate::{
    build::Layout,
    engine::{Runtime, worker::Worker},
    gear, item, snapshots, storage,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fmt::Write as _, path::Path};

#[derive(Clone, Debug, Serialize)]
pub struct Impact {
    pub slot: String,
    pub endpoint: String,
    pub socket_free: item::Stats,
    pub socket_effect: item::Stats,
    pub equipped_to_finished: item::Stats,
    pub warnings: Vec<String>,
    pub unavailable: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct BuildComparison {
    pub engine_version: String,
    pub engine_digest: String,
    pub branch: usize,
    pub basis: &'static str,
    pub character_revision: i64,
    pub item_fingerprint: String,
    pub rows: Vec<Impact>,
    pub warnings: Vec<String>,
}
impl Report {
    fn candidate(&self, branch: usize) -> Result<(Item, &'static str)> {
        self.item.check_ready()?;
        ensure!(
            self.warnings.is_empty() && self.conflicts.is_empty(),
            "Resolve the current item and targets before comparing."
        );
        let state = &self.progress.state;
        ensure!(
            state.phase == Phase::Work && state.miss.is_none(),
            "Resolve the outstanding observation before comparing."
        );
        if let Some(plan) = &self.proof.selected {
            let leaf = plan.paths.get(branch).context("Select a current branch")?;
            return Ok((
                leaf.finished_item.clone(),
                if plan.steps == 0 {
                    "Current item"
                } else {
                    "Verified branch"
                },
            ));
        }
        let goals = &self.request.goals;
        ensure!(
            branch == 0
                && self.proof.status == Status::NoProof
                && self.request.strategy.risk
                && goals.hard().next().is_some()
                && goals
                    .hard()
                    .all(|g| !g.total && g.roll.is_none() && g.tier.is_some()),
            "For a hypothetical comparison, opt into risk and choose explicit tier targets."
        );
        let mut item = self.item.clone();
        item.rarity = goals.final_rarity.unwrap_or(Rarity::Rare);
        for goal in goals.hard() {
            if !goal.met(&item) {
                item.insert(Line::new(goal.definition(&item)?, None)?)?;
            }
        }
        item.check_ready()?;
        ensure!(
            goals.met(&item),
            "Targets require unresolved changes to the current item."
        );
        Ok((item, "Hypothetical tiers · no reachability claim"))
    }
    /// Uses an isolated XML document and the same slot and skill checks as Upgrade Check.
    pub fn compare_copy(
        &self,
        xml: &str,
        skill: Option<&str>,
        branch: usize,
        worker: &mut Worker,
        cancel: &Cancel,
    ) -> Result<BuildComparison> {
        cancel.check()?;
        let (candidate, basis) = self.candidate(branch)?;
        let low = pob_item(&candidate, false)?;
        let high = pob_item(&candidate, true)?;
        let layout = Layout::from_xml(xml)?;
        let parsed = item::Item::parse(&low)?;
        ensure!(parsed.base == candidate.base, "Ambiguous replacement base");
        let slots = gear::positions(&parsed, &layout);
        ensure!(
            !slots.is_empty(),
            "No supported equipment position for this base."
        );
        let mut scenarios = vec![];
        for slot in slots {
            if low == high {
                scenarios.push(gear::Scenario::single("Fixed rolls", &slot, &low));
            } else {
                scenarios.push(gear::Scenario::single("Low rolls", &slot, &low));
                scenarios.push(gear::Scenario::single("High rolls", &slot, &high));
            }
        }
        cancel.check()?;
        let batch = gear::evaluate(xml, skill, &scenarios, Some(worker))?;
        cancel.check()?;
        let actual = batch
            .actual
            .context("Could not verify the equipped character.")?;
        let mut rows = Vec::new();
        for row in batch.rows {
            let mut failed = row.excluded.clone();
            let unmet = row
                .unmet
                .iter()
                .chain(&row.planned_unmet)
                .cloned()
                .collect::<Vec<_>>();
            if !unmet.is_empty() {
                failed = Some(unmet.join(" · "));
            }
            let mut warnings = row.warnings.clone();
            let mut equipped_to_finished = item::Stats::new();
            if let Some(stats) = row.final_stats().filter(|_| failed.is_none()) {
                let damage = row.comparable_dps && gear::same_skill(&actual, stats);
                if !damage {
                    warnings.push(
                        "Damage omitted because the same usable skill could not be verified."
                            .into(),
                    )
                }
                equipped_to_finished = gear::difference(&actual, stats, damage);
            } else if failed.is_none() {
                failed = Some("Calculator could not validate the finished equipment.".into());
            }
            rows.push(Impact {
                slot: row.slots.join(" + "),
                endpoint: row.key,
                socket_free: if failed.is_none() {
                    row.delta
                } else {
                    Default::default()
                },
                socket_effect: if failed.is_none() {
                    row.planned_delta
                } else {
                    Default::default()
                },
                equipped_to_finished,
                warnings,
                unavailable: failed,
            });
        }
        Ok(BuildComparison {
            engine_version: worker.info.revision.version.clone(),
            engine_digest: worker.info.digest.clone(),
            branch,
            basis,
            character_revision: 0,
            item_fingerprint: candidate.fingerprint(),
            rows,
            warnings: batch.warnings,
        })
    }

    pub fn compare_saved(
        &self,
        home: &Path,
        runtime: &Runtime,
        selection: &snapshots::Summary,
        branch: usize,
        cancel: &Cancel,
    ) -> Result<BuildComparison> {
        cancel.check()?;
        ensure!(
            self.league == selection.league,
            "Select a character in this league."
        );
        let read =
            || snapshots::require(&storage::open(home, false)?, &self.league, &selection.name);
        let saved = read()?;
        ensure!(
            saved.revision == selection.revision && saved.body.origin != snapshots::Origin::Manual,
            "The saved character changed or lacks a full build. Reload the local list."
        );
        let xml = saved.current_xml()?;
        let skill = selection
            .preferred_group
            .or(selection.main_group)
            .map(|g| format!("#{g}"));
        let mut result = runtime.run(home, |worker| {
            self.compare_copy(&xml, skill.as_deref(), branch, worker, cancel)
        })?;
        cancel.check()?;
        ensure!(
            read()?.revision == saved.revision,
            "This build changed during comparison. Reload the list."
        );
        result.character_revision = saved.revision;
        Ok(result)
    }
}

/// Build PoB text only from known base names, trusted templates and validated numbers.
/// Socket lines use PoB's rune marker for the separate socket-free comparison.
fn pob_item(item: &Item, high: bool) -> Result<String> {
    item.check_ready()?;
    ensure!(item.enchants.is_empty(), "Unverified enchantment");
    let mut raw = format!(
        "Item Class: {}\nRarity: {:?}\n",
        item.spec.class, item.rarity
    );
    if item.rarity == Rarity::Rare {
        raw.push_str("Crafted Example\n");
    }
    writeln!(
        raw,
        "{}\nItem Level: {}\nQuality: {}",
        item.base, item.item_level, item.quality
    )?;
    let req = &item.spec.requirements;
    let mut level = req["level"].as_u64().unwrap_or_default();
    for socket in &item.sockets {
        if let Some(a) = library().augments.get(socket) {
            level = level.max(u64::from(a.level));
        }
    }
    writeln!(raw, "LevelReq: {level}")?;
    for (field, key) in [
        ("strength", "Str"),
        ("dexterity", "Dex"),
        ("intelligence", "Int"),
    ] {
        if let Some(n) = req[field].as_u64().filter(|v| *v != 0) {
            writeln!(raw, "{key}Req: {n}")?;
        }
    }
    ensure!(
        item.spec.implicits.len() == item.implicits.len(),
        "Implicit count mismatch"
    );
    let mut implicit = Vec::new();
    for (effect, line) in item.spec.implicits.iter().zip(&item.implicits) {
        ensure!(
            !effect.is_empty(),
            "One base implicit lacks an effect. Comparison unavailable."
        );
        let text = if line == effect {
            endpoint(effect, high)?
        } else {
            render(effect, &super::model::values(line))?
        };
        implicit.extend(text.lines().map(String::from));
    }
    writeln!(raw, "Implicits: {}", implicit.len())?;
    for text in implicit {
        writeln!(raw, "{text}")?;
    }
    for l in &item.affixes {
        let text = match &l.rolls {
            Some(rolls) => render(&l.modifier.effect, rolls)?,
            None => endpoint(&l.modifier.effect, high)?,
        };
        ensure!(!text.is_empty(), "An affix lacks a verified effect.");
        writeln!(raw, "{text}")?;
    }
    for socket in &item.sockets {
        if socket != "empty" {
            let text = socket_effect(item, socket).context("Unknown augment effect")?;
            writeln!(raw, "{{rune}}{text}")?;
        }
    }
    Ok(raw)
}
fn endpoint(text: &str, high: bool) -> Result<String> {
    render(
        text,
        &ranges(text)
            .iter()
            .map(|r| if high { r.high } else { r.low })
            .collect::<Vec<_>>(),
    )
}

impl Impact {
    pub fn deltas(values: &item::Stats) -> String {
        let changes = values
            .iter()
            .filter(|(_, n)| n.abs() > 0.00001)
            .map(|(k, n)| format!("{k} {n:+.2}"))
            .collect::<Vec<_>>();
        if changes.is_empty() {
            "No measured change".into()
        } else {
            changes.join(" · ")
        }
    }
}
