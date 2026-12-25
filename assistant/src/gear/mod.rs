//! Evaluate immutable copies. The equipped build, socket-free comparison
//! and explicitly planned final configuration are three distinct results.
pub mod report;
use crate::{
    build::{self, Changes, Layout},
    engine::{Stats, worker::Worker},
    item::{self, Item, Requirements},
    loot,
    snapshots::Snapshot,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub fn positions(item: &Item, layout: &Layout) -> Vec<String> {
    if item.restricted("Unidentified") {
        return vec![];
    }
    let mut list = item::slots(&item.kind).to_vec();
    let label = item.class.to_lowercase();
    if item.base == "Maligaro's Perfection" || label.contains("transcendent arm") {
        list = vec!["Arm 1".into(), "Arm 2".into()]
    }
    if label.contains("transcendent leg") {
        list = vec!["Leg 1".into(), "Leg 2".into()]
    }
    if label.contains("assassin coin") {
        list = vec!["Prospero's Coin 1".into(), "Prospero's Coin 2".into()]
    }
    if item.kind == "jewel" {
        list.extend(layout.jewel_slots.iter().cloned())
    }
    list.retain(|name| match name.as_str() {
        "Ring 3" => layout.gear.contains_key(name),
        s if s.starts_with("Charm ") => s == "Charm 1" || layout.gear.contains_key(name),
        _ => true,
    });
    for name in &mut list {
        if name.starts_with("Weapon ") {
            name.push_str(crate::profiles::weapon_suffix(layout.weapon_set))
        }
    }
    list
}
#[derive(Clone, Debug)]
pub struct Scenario {
    pub key: String,
    pub changes: Changes,
}
impl Scenario {
    pub fn single(key: &str, slot: &str, raw: &str) -> Self {
        Self {
            key: key.into(),
            changes: BTreeMap::from([(slot.into(), Some(raw.into()))]),
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Resistance {
    pub cap: f64,
    pub before: f64,
    pub outgoing: f64,
    pub needed_to_cap: f64,
    pub after: f64,
    pub shortfall: f64,
}
pub fn resistance(
    before: &Stats,
    after: &Stats,
    element: &str,
    outgoing: f64,
) -> Option<Resistance> {
    let cap = after.stat(&format!("{element}_max"))?;
    let before = before.stat(&format!("{element}_uncapped"))?;
    let after = after.stat(&format!("{element}_uncapped"))?;
    Some(Resistance {
        cap,
        before,
        outgoing,
        needed_to_cap: (cap - before + outgoing).max(0.),
        after,
        shortfall: (cap - after).max(0.),
    })
}
#[derive(Debug, Clone, Serialize)]
pub struct ResultRow {
    pub key: String,
    pub slots: Vec<String>,
    pub before: Option<Stats>,
    pub after: Option<Stats>,
    pub planned: Option<Stats>,
    pub delta: item::Stats,
    pub planned_delta: item::Stats,
    pub resistance: BTreeMap<String, Resistance>,
    pub added: item::Stats,
    pub lost: Vec<String>,
    pub unmet: Vec<String>,
    pub planned_unmet: Vec<String>,
    pub warnings: Vec<String>,
    pub excluded: Option<String>,
    pub comparable_dps: bool,
}
impl ResultRow {
    pub fn final_stats(&self) -> Option<&Stats> {
        self.planned.as_ref().or(self.after.as_ref())
    }
    pub fn usable(&self) -> bool {
        self.excluded.is_none() && self.unmet.is_empty()
    }
    pub fn assessment(&self) -> &'static str {
        if self.excluded.is_some() {
            return "Unavailable";
        }
        if !self.unmet.is_empty() {
            return "Requirements";
        }
        if self.after.is_none() {
            return "Stats only";
        }
        if self
            .resistance
            .values()
            .any(|r| r.before >= r.cap && r.shortfall > 0.)
        {
            return "Loses cap";
        }
        if self.slots.iter().any(|s| s == "Boots")
            && let Some(&speed) = self.delta.get("speed")
        {
            if speed > 0. {
                return "Faster";
            }
            if speed < 0. {
                return "Slower";
            }
        }
        if !self.lost.is_empty() {
            return "Review loss";
        }
        if self.delta.get("dps").is_some_and(|s| *s > 0.) {
            return "More DPS";
        }
        if self.delta.get("life").is_some_and(|s| *s > 0.) {
            return "More life";
        }
        "Review"
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub actual: Option<Stats>,
    pub rows: Vec<ResultRow>,
    pub requested: Option<String>,
    pub warnings: Vec<String>,
}
pub fn difference(a: &Stats, b: &Stats, damage: bool) -> item::Stats {
    a.values
        .iter()
        .filter(|(k, _)| damage || *k != "dps")
        .filter_map(|(k, v)| Some((k.clone(), b.stat(k)? - v)))
        .collect()
}
pub fn same_skill(a: &Stats, b: &Stats) -> bool {
    a.skill_disabled.is_none()
        && b.skill_disabled.is_none()
        && a.skill == b.skill
        && a.skill_id == b.skill_id
        && !a.skill.is_empty()
        && a.weapon_set == b.weapon_set
        && a.stat("dps").is_some()
        && b.stat("dps").is_some()
}
fn totals(slot_items: &Changes) -> Result<item::Stats> {
    let mut sum = item::Stats::new();
    for raw in slot_items.values().flatten() {
        let i = Item::parse(raw).context("Unable to read an equipped or candidate item")?;
        for (key, value) in i.stats {
            *sum.entry(key).or_default() += value
        }
    }
    Ok(sum)
}
pub fn requirements(changes: &Changes, level: u32, stats: Option<&Stats>) -> Vec<String> {
    let mut unmet = BTreeSet::new();
    let mut check = |key: &str, amount: u32, slot: &str| {
        let have = if key == "level" {
            Some(level as f64)
        } else {
            stats.and_then(|s| s.stat(key))
        };
        if let Some(have) = have
            && have < amount as f64
        {
            unmet.insert(format!(
                "{slot} requires {amount} {key} (have {})",
                have.floor() as i64
            ));
        }
    };
    for (name, raw) in changes {
        let Some(raw) = raw else { continue };
        for (k, v) in Requirements::parse(raw).fields() {
            check(k, v, name)
        }
        if let Some(n) = stats.and_then(|s| s.item_levels.get(name)) {
            check("level", *n, name)
        }
    }
    if let Some(s) = stats {
        for key in ["strength", "dexterity", "intelligence"] {
            if let Some(value) = s.stat(&format!("required_{key}")) {
                check(key, value.ceil() as u32, "Build")
            }
        }
    }
    unmet.into_iter().collect()
}
/// A swap can make a different item illegal even when the calculator
/// returns no aggregate requirement. Check the printed requirements of
/// active items against precisely the variant whose stats will be scored.
fn active_requirements(
    layout: &Layout,
    changes: &Changes,
    original: Option<&Stats>,
    result: Option<&Stats>,
) -> Vec<String> {
    let mut active = changes.clone();
    let mut failures = vec![];
    if let Some(stats) = result {
        for (slot, text) in &layout.gear {
            if changes.contains_key(slot) {
                continue;
            }
            if stats.active_slots.contains_key(slot) {
                active.insert(slot.clone(), Some(text.clone()));
            } else if original.is_some_and(|s| s.active_slots.contains_key(slot)) {
                active.insert(slot.clone(), Some(text.clone()));
                failures.push(format!("Replacement disables unchanged {slot}"));
            }
        }
        if stats.stat("spirit_unreserved").is_some_and(|v| v < 0.) {
            failures.push("Insufficient Spirit".into());
        }
    }
    failures.extend(requirements(&active, layout.level, result));
    failures
}
fn lost_effects(before: &Changes, after: &Changes) -> Vec<String> {
    let mut lost = vec![];
    for (slot, raw) in before {
        let Some(old) = raw.as_ref().and_then(|s| Item::parse(s).ok()) else {
            continue;
        };
        let replacement = after
            .get(slot)
            .and_then(|s| s.as_deref())
            .unwrap_or_default();
        if old.rarity == "Unique" && !replacement.lines().any(|l| l.trim() == old.name) {
            lost.push(format!("{slot} loses unique effects of {}", old.name))
        }
        for r in &old.rolls {
            if (r.values.is_none() || r.values.as_ref().is_some_and(BTreeMap::is_empty))
                && !replacement.contains(&r.line)
            {
                lost.push(format!("{slot} loses {}", r.line))
            }
        }
        for l in old
            .raw
            .lines()
            .filter(|l| l.trim().starts_with("Grants Skill:"))
        {
            if !replacement.contains(l) {
                lost.push(format!("{slot} loses {}", l.trim()))
            }
        }
    }
    lost
}
fn stripped(changes: &Changes) -> Changes {
    changes
        .iter()
        .map(|(slot, raw)| (slot.clone(), raw.as_deref().map(item::without_sockets)))
        .collect()
}
struct Pair {
    before: usize,
    after: usize,
    planned: Option<usize>,
    old: Changes,
    new: Changes,
}
#[derive(Default)]
struct Inputs {
    known: BTreeMap<String, usize>,
    xmls: Vec<String>,
}
impl Inputs {
    fn add(&mut self, xml: String) -> usize {
        let index = self.xmls.len();
        *self.known.entry(item::hash(&xml)).or_insert_with(|| {
            self.xmls.push(xml);
            index
        })
    }
    fn pair(&mut self, xml: &str, layout: &Layout, scenario: &Scenario) -> Result<Pair> {
        let slots = &scenario.changes;
        let old = slots
            .keys()
            .map(|slot| (slot.clone(), layout.slot(slot).cloned()))
            .collect();
        let old_clean = stripped(&old);
        let new = stripped(slots);
        let before = if old_clean == old {
            0
        } else {
            self.add(build::variant(xml, &old_clean, None, None)?)
        };
        let after = self.add(build::variant(xml, &new, None, None)?);
        let planned = if &new == slots {
            None
        } else {
            Some(self.add(build::variant(xml, slots, None, None)?))
        };
        Ok(Pair {
            before,
            after,
            planned,
            old: old_clean,
            new,
        })
    }
}
/// Isolate one bad item without giving a successful score to an unmeasured swap.
pub fn calculate(worker: &mut Worker, xmls: &[String]) -> Vec<Result<Stats, String>> {
    if xmls.is_empty() {
        return vec![];
    }
    if xmls.len() <= 16 && xmls.iter().map(String::len).sum::<usize>() < 12 * 1024 * 1024 {
        match worker.calculate(xmls.to_vec()) {
            Ok(stats) => return stats.into_iter().map(Ok).collect(),
            Err(e) if xmls.len() == 1 => return vec![Err(e.to_string())],
            Err(_) => {} // Narrow down which item failed before reporting it.
        }
    }
    if xmls.len() == 1 {
        return vec![Err(
            "Build is too large for the calculator packet.".to_owned()
        )];
    }
    let (a, b) = xmls.split_at(xmls.len() / 2);
    let mut first = calculate(worker, a);
    first.extend(calculate(worker, b));
    first
}
pub(crate) fn validate_swap(stats: &Stats, scenario: &Scenario) -> Option<String> {
    for (slot, raw) in &scenario.changes {
        if let Some(text) = raw {
            let Ok(item) = Item::parse(text) else {
                return Some("Unrecognized replacement".into());
            };
            let Some(name) = stats.slots.get(slot) else {
                return Some(format!("PoB2 rejected the item in {slot}"));
            };
            if !item.base.contains(name) && !name.contains(&item.base) {
                return Some(format!("A different item was selected in {slot}"));
            }
            if !slot.starts_with("Flask ")
                && !slot.starts_with("Charm ")
                && !stats.active_slots.contains_key(slot)
            {
                return Some(format!("{slot} is inactive for this build or weapon set"));
            }
        } else if stats.slots.contains_key(slot) {
            return Some(format!("PoB2 retained {slot}"));
        }
    }
    None
}
pub fn evaluate(
    xml: &str,
    skill: Option<&str>,
    scenarios: &[Scenario],
    worker: Option<&mut Worker>,
) -> Result<Batch> {
    ensure!(
        scenarios.len() <= 4096,
        "Split this comparison into smaller batches"
    );
    let mut warnings = Vec::new();
    let layout = Layout::from_xml(xml)?;
    let selection = skill.map(|name| layout.find(name)).transpose();
    let expected = match selection {
        Ok(chosen) => chosen.or_else(|| layout.main_skill()),
        Err(_) => {
            warnings.push(
                "Requested skill is missing or ambiguous. Damage comparisons are unavailable."
                    .into(),
            );
            None
        }
    };
    let encoded = expected.map(|s| format!("#{}", s.group));
    let xml = build::variant(xml, &Changes::new(), encoded.as_deref(), None)?;
    let mut inputs = Inputs::default();
    inputs.add(xml.clone());
    let simulated = worker.is_some();
    let mut out = Batch {
        actual: None,
        rows: Vec::new(),
        requested: skill.map(str::to_owned),
        warnings,
    };
    if !simulated {
        out.warnings.push("Stats only. Changes are sums of parsed item modifiers. Attribute checks, interactions and damage need the calculator.".into())
    }
    let mut available = worker;
    let size = (12_000_000 / xml.len().max(1)).clamp(1, 32);
    // Keep requests bounded on large characters and deduplicate unchanged baselines.
    for block in scenarios
        .chunks(size)
        .chain((scenarios.is_empty()).then_some(&[][..]))
    {
        let pairs = block
            .iter()
            .map(|s| inputs.pair(&xml, &layout, s))
            .collect::<Result<Vec<_>>>()?;
        let results = if let Some(ref mut w) = available {
            let rows = if let Some(actual) = &out.actual {
                let mut v = vec![Ok(actual.clone())];
                v.extend(calculate(w, &inputs.xmls[1..]));
                v
            } else {
                calculate(w, &inputs.xmls)
            };
            let actual = rows[0]
                .as_ref()
                .map_err(|s| anyhow::anyhow!("{s} Try Stats only."))?;
            if !block.is_empty() {
                w.verify_control(&xml, actual)?;
            }
            if out.actual.is_none() {
                if let Some(message) = &actual.mechanic_warning {
                    out.warnings.push(message.clone())
                }
                out.actual = Some(actual.clone());
            }
            rows
        } else {
            vec![Err(String::new()); inputs.xmls.len()]
        };
        for (case, pair) in block.iter().zip(pairs) {
            let mut warnings = Vec::new();
            let before = results[pair.before].clone().ok();
            let after = results[pair.after].clone().ok();
            let planned = pair.planned.and_then(|i| results[i].clone().ok());
            let mut excluded = if simulated {
                [Some(pair.before), Some(pair.after), pair.planned]
                    .into_iter()
                    .flatten()
                    .find_map(|i| results[i].as_ref().err().cloned())
            } else {
                None
            };
            let mut resistance_map = BTreeMap::new();
            let mut delta = item::Stats::new();
            let mut planned_delta = item::Stats::new();
            let mut comparable_dps = false;
            let parsed = totals(&pair.old).and_then(|old| totals(&pair.new).map(|new| (old, new)));
            let (old, new) = match parsed {
                Ok(items) => items,
                Err(error) => {
                    excluded = Some(error.to_string());
                    (item::Stats::new(), item::Stats::new())
                }
            };
            let mut added = new.clone();
            for (k, v) in &old {
                *added.entry(k.clone()).or_default() -= v
            }
            if let (Some(a), Some(b), Some(current)) = (&before, &after, &out.actual) {
                excluded = excluded
                    .or_else(|| validate_swap(b, case))
                    .or_else(|| planned.as_ref().and_then(|s| validate_swap(s, case)));
                comparable_dps = excluded.is_none()
                    && expected.is_some_and(|s| {
                        s.name == a.skill && (s.skill_id.is_empty() || s.skill_id == a.skill_id)
                    })
                    && a.weapon_set == layout.weapon_set
                    && same_skill(current, a)
                    && same_skill(a, b);
                if !comparable_dps {
                    warnings.push("DPS withheld. Check the skill, weapon set and equipment.".into())
                }
                delta = difference(a, b, comparable_dps);
                if let Some(c) = &planned {
                    planned_delta = difference(b, c, comparable_dps && same_skill(b, c))
                }
                for key in ["fire", "cold", "lightning", "chaos"] {
                    if let Some(r) =
                        resistance(a, b, key, old.get(key).copied().unwrap_or_default())
                    {
                        resistance_map.insert(key.into(), r);
                    }
                }
                if let Some(text) = &b.mechanic_warning {
                    warnings.push(text.clone())
                }
            }
            let unmet =
                active_requirements(&layout, &pair.new, out.actual.as_ref(), after.as_ref());
            let planned_unmet = planned
                .as_ref()
                .map(|p| active_requirements(&layout, &case.changes, out.actual.as_ref(), Some(p)))
                .unwrap_or_default();
            if !planned_unmet.is_empty() {
                planned_delta.remove("dps");
                warnings.push(format!("Planned sockets: {}", planned_unmet.join(", ")));
            }
            if !unmet.is_empty() {
                comparable_dps = false;
                delta.remove("dps");
                planned_delta.remove("dps");
            }
            out.rows.push(ResultRow {
                key: case.key.clone(),
                slots: case.changes.keys().cloned().collect(),
                before,
                after,
                planned,
                delta,
                planned_delta,
                resistance: resistance_map,
                added,
                lost: lost_effects(&pair.old, &pair.new),
                unmet,
                planned_unmet,
                warnings,
                excluded,
                comparable_dps,
            });
        }
        inputs = Inputs::default();
        inputs.add(xml.clone());
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub league: String,
    pub name: String,
    pub revision: i64,
    pub ids: Vec<i64>,
    pub drops: Vec<loot::Drop>,
    pub origins: Vec<usize>,
    pub batch: Batch,
}
pub fn compare(
    saved: &Snapshot,
    run: &loot::Run,
    skill: Option<&str>,
    worker: Option<&mut Worker>,
) -> Result<Comparison> {
    ensure!(
        run.league == saved.league,
        "Select drops from this character's league"
    );
    let xml = saved.current_xml()?;
    let layout = Layout::from_xml(&xml)?;
    let mut scenarios = vec![];
    let mut origins = vec![];
    let mut ids = vec![];
    let mut unsupported = vec![];
    for (i, drop) in run.table.iter().enumerate() {
        ensure!(
            drop.owner.is_empty() || drop.owner == saved.name,
            "This drop belongs to a different character"
        );
        if let Some(id) = drop.loot_id {
            ids.push(id)
        }
        let prior = scenarios.len();
        if let Some(item) = &drop.item {
            for slot in positions(item, &layout) {
                scenarios.push(Scenario::single(
                    &format!("{}:{slot}", drop.fingerprint),
                    &slot,
                    &item.raw,
                ));
                origins.push(i);
            }
        }
        if scenarios.len() == prior {
            unsupported.push(format!(
                "{} has no supported position in the active set",
                drop.name
            ))
        }
    }
    let mut batch = evaluate(&xml, skill, &scenarios, worker)?;
    batch.warnings.extend(unsupported);
    batch.warnings.extend(
        saved
            .warnings()
            .iter()
            .filter(|w| batch.actual.is_none() || !w.starts_with("Stats only."))
            .cloned(),
    );
    if !saved.manual.is_empty() {
        batch
            .warnings
            .push("Includes your manual equipment reports.".into())
    }
    if !saved.conflicts.is_empty() {
        batch.warnings.push(format!(
            "Review conflicting reports for {}",
            saved.conflicts.join(", ")
        ))
    }
    batch.warnings.sort();
    batch.warnings.dedup();
    Ok(Comparison {
        league: saved.league.clone(),
        name: saved.name.clone(),
        revision: saved.revision,
        ids,
        drops: run.table.clone(),
        origins,
        batch,
    })
}

/// Shared saved-drop entry point for the desktop and console. Recent is resolved
/// here. After the first comparison the desktop retains the explicit IDs.
pub struct Check {
    pub source: loot::Source,
    pub last: Option<usize>,
    pub skill: Option<String>,
    pub estimates: bool,
}
impl Check {
    pub fn run(
        self,
        home: &std::path::Path,
        saved: &Snapshot,
        runtime: &crate::engine::Runtime,
        at: i64,
    ) -> Result<Comparison> {
        let options = loot::Options {
            league: Some(saved.league.clone()),
            owner: saved.name.clone(),
            offline: true,
            read_only: true,
            last: self.last,
            ..Default::default()
        };
        let run = loot::run(
            home,
            &options,
            self.source,
            &mut crate::input::WindowsHistory,
            at,
        )?;
        ensure!(
            !run.table.is_empty(),
            "Choose saved drops from Quick Loot or Loot History first."
        );
        let local = || compare(saved, &run, self.skill.as_deref(), None);
        let result = if self.estimates || saved.body.origin == crate::snapshots::Origin::Manual {
            local()?
        } else {
            match runtime.run(home, |worker| {
                compare(saved, &run, self.skill.as_deref(), Some(worker))
            }) {
                Ok(result) => result,
                Err(error) if error.is::<crate::engine::Unavailable>() => {
                    let mut result = local()?;
                    result
                        .batch
                        .warnings
                        .insert(0, format!("{error} Showing Stats only."));
                    result
                }
                Err(error) => return Err(error),
            }
        };
        let current = crate::snapshots::require(
            &crate::storage::open(home, false)?,
            &saved.league,
            &saved.name,
        )?;
        ensure!(
            current.revision == saved.revision,
            "The saved character changed during comparison. Please retry."
        );
        Ok(result)
    }
}
