use super::{
    Options,
    fit::{self, Fit},
    groups::Groups,
    materials::{Order, Resources, Supply},
};
use crate::{
    build::{Changes, Layout},
    engine, gear,
    item::{Requirements, Stats},
    money::{self, Amounts},
    plans::budget::Cost,
    profiles::{self, Profile},
    runes::Book,
    snapshots::Snapshot,
    stash::Balances,
};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub type Swaps = BTreeMap<String, String>;
#[derive(Clone, Debug, Serialize)]
pub struct Simulation {
    pub before: engine::Stats,
    pub after: engine::Stats,
    pub delta: Stats,
    pub ignored_socket_slots: Vec<String>,
}
impl Simulation {
    fn new(a: &engine::Stats, b: &engine::Stats, slots: Vec<String>) -> Self {
        let mut delta = gear::difference(a, b, gear::same_skill(a, b) && a.stat("dps") > Some(0.));
        delta.retain(|_, v| *v != 0.);
        Self {
            before: a.clone(),
            after: b.clone(),
            delta,
            ignored_socket_slots: slots,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Final {
    pub totals: Stats,
    pub delta: Stats,
    pub minimums: Stats,
    pub runes: BTreeMap<String, Vec<String>>,
    pub source: &'static str,
}
#[derive(Clone, Debug, Serialize)]
pub struct ResultRow {
    pub swaps: Swaps,
    pub score: f64,
    pub estimated_score: f64,
    pub value: Option<f64>,
    pub fit: Fit,
    #[serde(flatten)]
    pub cost: Cost,
    pub resources: Resources,
    pub replaced_runes: BTreeMap<String, Vec<String>>,
    pub item_delta: Stats,
    pub delta: Stats,
    pub qualifies: bool,
    pub verified: bool,
    pub unmet: Vec<String>,
    pub unverified_minimums: Vec<String>,
    #[serde(rename = "final")]
    pub end: Final,
    pub losses: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulation: Option<Simulation>,
    pub base: Value,
    #[serde(skip)]
    pub changed: bool,
    #[serde(skip)]
    pub raw: Changes,
}
impl ResultRow {
    pub fn gap(&self) -> (usize, f64) {
        (
            self.unmet.len() + self.unverified_minimums.len(),
            self.fit.deficits.values().sum(),
        )
    }
    pub fn speed(&self) -> f64 {
        self.end.delta.get("speed").copied().unwrap_or_default()
    }
    pub fn refresh(&mut self) {
        self.score = self.fit.score;
        self.value = (!self.cost.cost.is_zero())
            .then(|| self.score / money::number(self.cost.cost))
            .filter(|n| n.is_finite());
        self.unverified_minimums = self.fit.unknown_minimums.clone();
        self.qualifies = self.unmet.is_empty()
            && self.unverified_minimums.is_empty()
            && self.fit.deficits.is_empty();
    }
}

pub struct ContextData<'a> {
    pub opt: &'a Options,
    pub layout: Layout,
    pub book: &'a Book,
    pub supply: Supply,
    pub groups: Groups,
    pub profile: Profile,
    pub baseline: Stats,
    pub measured: Option<engine::Stats>,
    pub requirements: BTreeMap<String, Requirements>,
    pub unresolved: Vec<String>,
    pub protect: BTreeSet<String>,
}
pub struct Basket {
    pub swaps: Swaps,
    pub prices: Amounts,
    pub used: Balances,
}
pub fn unresolved(
    db: &Connection,
    s: &Snapshot,
    layout: &Layout,
    slots: &[String],
) -> Result<Vec<String>> {
    let mut keys = s.conflicts.clone();
    if s.body.origin == crate::snapshots::Origin::Manual {
        let notes = profiles::notes(db, s)?;
        for slot in slots {
            if (notes["items"].get(slot).is_some() || profiles::CORE.contains(&slot.as_str()))
                && !s.reported.contains_key(slot)
                && layout.slot(slot).is_none()
            {
                keys.push(slot.clone());
            }
        }
    }
    keys.sort();
    keys.dedup();
    Ok(keys)
}
impl ContextData<'_> {
    pub fn floors(&self, totals: &Stats) -> Stats {
        let mut floors = self.profile.minimums.clone();
        if let Some(cfg) = &self.opt.sockets {
            floors.extend(cfg.minimum.clone());
            for k in &self.protect {
                if let Some(v) = self.baseline.get(k) {
                    let n = floors.entry(k.clone()).or_insert(*v);
                    *n = n.max(*v);
                }
            }
            for (k, v) in &cfg.buffer {
                let target = totals
                    .get(&format!("{k}_max"))
                    .copied()
                    .unwrap_or(75.)
                    .max(floors.get(k).copied().unwrap_or_default())
                    + v;
                let n = floors.entry(format!("{k}_uncapped")).or_insert(target);
                *n = n.max(target);
            }
        }
        floors
    }
    pub fn basket(&self, indices: &[usize]) -> Result<Option<Basket>> {
        let mut keys = BTreeSet::new();
        let mut prices = Amounts::new();
        let mut swaps = Swaps::new();
        let mut used = Balances::new();
        for (slot, c) in self.groups.selected(indices) {
            if let Some(id) = &c.id {
                if !keys.insert(c.key.as_ref().unwrap()) {
                    return Ok(None);
                }
                swaps.insert(slot.into(), id.clone());
                money::add(&mut prices, &c.price)?;
            }
            for (name, n) in &c.used {
                *used.entry(name.clone()).or_default() += n;
            }
        }
        Ok(Some(Basket {
            swaps,
            prices,
            used,
        }))
    }
    pub fn delta(&self, indices: &[usize]) -> Stats {
        let mut totals = Stats::new();
        for (g, i) in self.groups.all.iter().zip(indices) {
            if *i == 0 {
                continue;
            }
            for (k, v) in &g.choices[*i].stats {
                *totals.entry(k.clone()).or_default() += v;
            }
            for (k, v) in &g.choices[0].stats {
                *totals.entry(k.clone()).or_default() -= v;
            }
        }
        totals.retain(|_, n| *n != 0.);
        totals
    }
    pub(super) fn effective(&self, item_delta: &Stats, totals: &Stats) -> Stats {
        let mut delta = item_delta.clone();
        if self.opt.sockets.is_some() {
            delta.retain(|k, _| !self.baseline.contains_key(k));
            delta.extend(fit::delta(&self.baseline, totals, false));
        }
        delta
    }
    pub fn estimate(&self, indices: &[usize], swaps: Swaps, order: Order) -> Result<ResultRow> {
        let mut raw = Changes::new();
        let mut runes = BTreeMap::new();
        let mut replaced = BTreeMap::new();
        let mut uniques = json!({});
        let item_delta = self.delta(indices);
        let mut base_delta = Stats::new();
        for (group, index) in self.groups.all.iter().zip(indices) {
            let slot = group.slot.as_str();
            let c = &group.choices[*index];
            if !c.names.is_empty() {
                runes.insert(slot.to_owned(), c.names.clone());
            }
            if !c.lost.is_empty() {
                replaced.insert(slot.to_owned(), c.lost.clone());
            }
            if let Some(text) = &c.text {
                raw.insert(slot.into(), Some(text.clone()));
            }
            if c.id.is_some() {
                let old = &group.choices[0];
                for (k, v) in &old.base {
                    *base_delta.entry(k.clone()).or_default() -= v;
                }
                if let Some(info) = &old.unique {
                    uniques[slot] = info.clone();
                }
                for (k, v) in &c.base {
                    *base_delta.entry(k.clone()).or_default() += v;
                }
            }
        }
        let totals = fit::project(&self.baseline, &item_delta);
        let minimums = self.floors(&totals);
        let delta = self.effective(&item_delta, &totals);
        let fit = fit::evaluate(&self.profile, &delta, None, &totals, &minimums)?;
        let unmet = self.unmet(&raw, &totals, &runes, &item_delta, None);
        let losses = json!({"uniques":uniques,"rolls":item_delta.iter().filter(|(_,n)|**n<0.).collect::<BTreeMap<_,_>>()});
        let base = json!({"delta":base_delta,"ignored_socket_slots":swaps.keys().collect::<Vec<_>>(),"source":"item estimate"});
        let mut row = ResultRow {
            score: fit.score,
            estimated_score: fit.score,
            fit,
            swaps,
            value: None,
            cost: order.cost,
            resources: order.resources,
            replaced_runes: replaced,
            item_delta,
            delta: delta.clone(),
            qualifies: false,
            verified: false,
            unmet,
            unverified_minimums: vec![],
            end: Final {
                totals,
                delta,
                minimums,
                runes,
                source: "estimate",
            },
            losses,
            simulation: None,
            base,
            changed: !raw.is_empty(),
            raw,
        };
        row.refresh();
        Ok(row)
    }
    pub fn bind(&self, indices: &[usize]) -> Result<ResultRow> {
        let info = self.basket(indices)?.context("Repeated copy")?;
        let order = self
            .supply
            .order(&info.used, info.prices)
            .map_err(|e| e.reject)?;
        self.estimate(indices, info.swaps, order)
    }
    fn unmet(
        &self,
        changes: &Changes,
        totals: &Stats,
        runes: &BTreeMap<String, Vec<String>>,
        delta: &Stats,
        measured: Option<&engine::Stats>,
    ) -> Vec<String> {
        let mut unmet = BTreeSet::new();
        let mut check = |slot: &str, req: Requirements| {
            if let Some(stats) = measured
                && !stats.active_slots.contains_key(slot)
                && !changes.contains_key(slot)
            {
                return;
            }
            for (k, n) in req.fields() {
                if n == 0 {
                    continue;
                }
                let value = if k == "level" {
                    Some(f64::from(self.layout.level))
                } else {
                    totals.get(k).copied()
                };
                if value.is_none_or(|v| v < f64::from(n)) {
                    unmet.insert(format!("{slot} requires {n} {k}"));
                }
            }
        };
        for (slot, req) in &self.requirements {
            if !changes.contains_key(slot) {
                check(slot, req.clone());
            }
        }
        for (slot, raw) in changes {
            if let Some(raw) = raw {
                check(slot, Requirements::parse(raw));
            }
        }
        if let Some(stats) = measured {
            unmet.extend(gear::requirements(changes, self.layout.level, Some(stats)));
            for (slot, n) in &stats.item_levels {
                if stats.active_slots.contains_key(slot) && *n > self.layout.level {
                    unmet.insert(format!("{slot} requires level {n}"));
                }
            }
        }
        for name in runes.values().flatten() {
            if let Ok(r) = self.book.get(name)
                && r.level > self.layout.level
            {
                unmet.insert(format!("{name} requires level {}", r.level));
            }
        }
        for slot in &self.unresolved {
            unmet.insert(format!("Unresolved gear in {slot}"));
        }
        for k in &self.protect {
            if !self.baseline.contains_key(k) && delta.get(k).is_some_and(|v| *v < 0.) {
                unmet.insert(format!("Protected effect {k}"));
            }
        }
        if totals.get("spirit_unreserved").is_some_and(|v| *v < 0.) {
            unmet.insert("Insufficient Spirit".into());
        }
        unmet.into_iter().collect()
    }
    pub fn apply(
        &self,
        candidate: &mut ResultRow,
        measured: Option<&gear::ResultRow>,
        actual: &engine::Stats,
    ) -> Result<()> {
        if let Some(v) = &self.measured {
            ensure!(
                v.equivalent(actual),
                "Equipped baseline changed during simulation"
            );
        }
        let mut pair = (actual, actual);
        let mut ignored = vec![];
        if let Some(row) = measured {
            ensure!(
                row.excluded.is_none(),
                "{}",
                row.excluded.as_deref().unwrap_or_default()
            );
            let a = row.before.as_ref().context("Missing before calculation")?;
            let b = row.after.as_ref().context("Missing after calculation")?;
            if self.opt.sockets.is_some() {
                pair = (actual, row.final_stats().context("Missing final layout")?);
                candidate.base = json!(Simulation::new(a, b, row.slots.clone()));
            } else {
                pair = (a, b);
                ignored = row.slots.clone();
            }
        }
        let (before, after) = pair;
        fit::measured(before, after)?;
        ensure!(
            after.level == self.layout.level && after.weapon_set == self.layout.weapon_set,
            "Level or weapon set changed"
        );
        ensure!(
            before
                .active_slots
                .keys()
                .all(|slot| candidate.raw.contains_key(slot)
                    || after.active_slots.contains_key(slot)),
            "Replacement disabled an unchanged item"
        );
        let mut totals = after.values.clone();
        totals.insert("level".into(), f64::from(after.level));
        let floors = self.floors(&totals);
        candidate.fit = fit::evaluate(
            &self.profile,
            &candidate.item_delta,
            Some(pair),
            &totals,
            &floors,
        )?;
        candidate.unmet = self.unmet(
            &candidate.raw,
            &totals,
            &candidate.end.runes,
            &candidate.item_delta,
            Some(after),
        );
        let simulation = Simulation::new(before, after, ignored);
        candidate.end.totals = totals;
        candidate.end.source = "PoB2";
        candidate.end.minimums = floors;
        candidate.end.delta = simulation.delta.clone();
        candidate.simulation = Some(simulation);
        candidate.verified = true;
        candidate.refresh();
        Ok(())
    }
}
pub fn requirements(layout: &Layout) -> BTreeMap<String, Requirements> {
    layout
        .gear
        .iter()
        .filter(|(k, _)| profiles::active(k, layout))
        .map(|(k, v)| (k.clone(), Requirements::parse(v)))
        .collect()
}
