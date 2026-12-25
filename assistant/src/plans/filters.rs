//! Search defaults are derived once from the analysis. Player edits override
//! them independently of the current level, current wallet and saved offers.
use super::{Plan, budget::Budget};
use crate::{
    analysis,
    build::Layout,
    item::{self, Item, Stats},
    money, profiles,
    runes::Book,
    score,
    snapshots::Snapshot,
    storage,
    trade::{
        self,
        links::{Ceiling, Links, Variant, Window},
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Defaults {
    pub category: Option<String>,
    pub minimums: Stats,
    pub variants: BTreeMap<String, Stats>,
    pub priorities: Vec<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Edit {
    pub minimums: BTreeMap<String, Option<f64>>,
    pub category: Option<String>,
    pub base: Option<String>,
    pub rarity: Option<String>,
    pub max_price: Option<f64>,
    pub url: Option<String>,
    pub future_url: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Assisted {
    pub level: Option<u32>,
    pub future_level: Option<u32>,
    pub created_at: Option<String>,
    pub defaults: BTreeMap<String, Defaults>,
    pub edits: BTreeMap<String, Edit>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Search {
    #[serde(flatten)]
    pub window: Window,
    #[serde(flatten)]
    pub links: Links,
    pub compatible_types: Vec<String>,
    pub priorities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faster_boots_min: Option<f64>,
}
#[derive(Default, Serialize, Debug)]
pub struct Searches {
    pub current: BTreeMap<String, Search>,
    pub future: BTreeMap<String, Search>,
    pub created_at: Option<String>,
    pub level_changed: bool,
}
impl Searches {
    pub fn all(&self) -> impl Iterator<Item = (&'static str, &String, &Search)> {
        self.current
            .iter()
            .map(|(s, v)| ("current", s, v))
            .chain(self.future.iter().map(|(s, v)| ("future", s, v)))
    }
}
pub fn compatible(slot: &str, layout: &Layout) -> Vec<String> {
    if !profiles::active(slot, layout) {
        return vec![];
    }
    item::kinds()
        .filter(|kind| {
            let i = Item {
                kind: (*kind).clone(),
                ..Default::default()
            };
            crate::gear::positions(&i, layout).iter().any(|k| k == slot)
        })
        .cloned()
        .collect()
}
impl Assisted {
    pub fn validate(&self, layout: &Layout, league: &str, slots: &[String]) -> Result<()> {
        if let Some(level) = self.future_level {
            ensure!((1..=100).contains(&level), "Invalid future level")
        }
        for (slot, e) in &self.edits {
            ensure!(slots.contains(slot), "Edit a selected slot");
            if let Some(cat) = &e.category {
                ensure!(
                    compatible(slot, layout).contains(cat),
                    "Incompatible category for {slot}"
                )
            }
            if let Some(base) = &e.base {
                super::token(base)?;
            }
            if let Some(r) = &e.rarity {
                ensure!(
                    matches!(r.as_str(), "Normal" | "Magic" | "Rare" | "Unique"),
                    "Unsupported rarity"
                )
            }
            for u in [&e.url, &e.future_url].into_iter().flatten() {
                trade::buyout(u, league)?;
            }
            for (key, n) in &e.minimums {
                ensure!(
                    item::field(key) && n.is_none_or(|v| v.is_finite() && v >= 0.),
                    "Unknown or invalid minimum for {key}"
                )
            }
            ensure!(
                e.max_price.is_none_or(|v| v.is_finite() && v >= 0.),
                "Invalid maximum price"
            );
        }
        for (slot, d) in &self.defaults {
            ensure!(
                slots.contains(slot)
                    && d.category
                        .as_ref()
                        .is_none_or(|v| v.is_empty() || compatible(slot, layout).contains(v)),
                "Incompatible default category for {slot}"
            );
            for (key, n) in d
                .minimums
                .iter()
                .chain(d.variants.values().flat_map(|m| m.iter()))
            {
                ensure!(
                    item::field(key) && n.is_finite() && *n >= 0.,
                    "Unknown or invalid default for {key}"
                );
            }
        }
        Ok(())
    }
    pub fn patch(
        &mut self,
        slots: &[String],
        layout: &Layout,
        league: &str,
        patch: &Value,
    ) -> Result<()> {
        let mut next = self.clone();
        for (slot, fields) in patch
            .as_object()
            .context("Supply an object keyed by slot")?
        {
            ensure!(slots.contains(slot), "Edit a selected slot");
            let mut merged = json!(next.edits.get(slot).cloned().unwrap_or_default());
            for (k, v) in fields
                .as_object()
                .context("Supply fields for each selected slot")?
            {
                if v.is_null() {
                    ensure!(merged.get(k).is_some(), "Unknown filter field {k}");
                    merged.as_object_mut().unwrap().remove(k);
                } else if k == "minimums" {
                    for (stat, n) in v.as_object().context("Expected minimum stat values")? {
                        merged[k][stat] = n.clone();
                    }
                } else {
                    merged[k] = v.clone();
                }
            }
            next.edits
                .insert(slot.clone(), serde_json::from_value(merged)?);
        }
        next.validate(layout, league, slots)?;
        *self = next;
        Ok(())
    }
}
fn grouped(key: &str) -> String {
    score::grouped(&Stats::from([(key.to_owned(), 1.)]))
        .into_keys()
        .next()
        .unwrap()
}
/// Initialize a draft without persisting any snapshot, real-time quote or
/// new market observation. The budget and level are resolved again on read.
pub fn initialize(
    db: &Connection,
    s: &Snapshot,
    plan: &mut Plan,
    report: &analysis::Report,
    book: &Book,
    future: Option<u32>,
    at: i64,
) -> Result<Value> {
    let layout = super::check_slots(s, &plan.slots)?;
    ensure!(
        future.is_none_or(|level| level > layout.level && level <= 100),
        "Choose a later level up to 100"
    );
    let mut defaults = BTreeMap::new();
    let mut filters = json!({});
    let rules = storage::rules(db)?;
    let targets = &report.targets;
    let mut weights = Stats::new();
    for (stat, n) in profiles::profile(db, s)?.weights {
        let w = weights.entry(grouped(&stat)).or_default();
        *w = w.max(n);
    }
    for slot in &plan.slots {
        let item = layout
            .slot(slot)
            .filter(|_| !s.conflicts.contains(slot))
            .and_then(|r| Item::parse(r).ok());
        let category = analysis::category(slot, item.as_ref());
        let points = report.points(slot);
        let (preserve, needs) = item
            .as_ref()
            .map(|i| analysis::replacement(book, slot, i, targets))
            .unwrap_or_default();
        let mut minimums = preserve.clone();
        minimums.retain(|k, v| item::field(k) && *v > 0.);
        if let Some(i) = &item
            && slot == "Boots"
            && i.stat("speed") > 0.
        {
            minimums.insert("speed".into(), i.stat("speed"));
        }
        let rolls = item
            .as_ref()
            .map(|i| score::grouped(&i.stats))
            .unwrap_or_default();
        let rule = rules.get(&category);
        let mut priorities = vec![];
        let mut gaps = json!({});
        if let Some(rule) = rule {
            for (k, [target, cap]) in &rule.stats {
                if *cap > 0. && weights.get(k).is_none_or(|n| *n > 0.) {
                    let w = weights.get(k).copied().unwrap_or_default();
                    priorities.push((k.clone(), *target, w, *cap));
                }
            }
            for (key, t) in targets {
                if t.gap.is_some_and(|v| v > 0.)
                    && rule.stats.get(&grouped(key)).is_some_and(|r| r[1] > 0.)
                {
                    gaps[key] = json!(t);
                }
            }
        }
        priorities.sort_by(|a, b| {
            (b.1 * b.2)
                .total_cmp(&(a.1 * a.2))
                .then(b.3.total_cmp(&a.3))
        });
        priorities.truncate(5);
        let mut variants = BTreeMap::new();
        let mut summary = vec![];
        for (k, target, weight, cap) in &priorities {
            if *weight > 0. && item::field(k) && k != "speed" {
                variants.insert(k.clone(), Stats::from([(k.clone(), *target)]));
            }
            summary.push(
                json!({"stat":k,"target":target,"weight":weight,"cap":cap,"current":rolls.get(k)}),
            );
        }
        let elemental: Stats = ["fire", "cold", "lightning"]
            .into_iter()
            .filter_map(|k| Some((k.into(), needs.get(k)?.needed)))
            .collect();
        if !elemental.is_empty() {
            variants.insert("elemental_targets".into(), elemental);
        }
        let types = compatible(slot, &layout);
        let category = types.contains(&category).then_some(category);
        filters[slot] = json!({"type":category,"compatible_types":types,"required_level_max":layout.level,
            "current":{"name":item.as_ref().map(|i|&i.name),"base":item.as_ref().map(|i|&i.base),"stats":item.as_ref().map(|i|&i.stats),"points":points},
            "keep":rule.map(|r|r.keep),"preserve":preserve,"replacement_needs":needs,"gaps":gaps,"priorities":summary,"note":report.skipped.get(slot)});
        defaults.insert(
            slot.clone(),
            Defaults {
                category,
                minimums,
                variants,
                priorities: priorities.into_iter().map(|p| p.0).collect(),
            },
        );
    }
    plan.assisted = Assisted {
        level: Some(layout.level),
        created_at: Some(storage::timestamp(at)),
        future_level: future,
        defaults,
        edits: BTreeMap::new(),
    };
    Ok(filters)
}

fn window(
    w: Window,
    d: &Defaults,
    edit: &Edit,
    saved: Option<&str>,
    types: &[String],
    speed: Option<f64>,
) -> Result<Search> {
    let overridden = edit.minimums.keys().cloned().collect();
    let optional = d
        .minimums
        .keys()
        .filter(|k| !edit.minimums.contains_key(*k) && k.as_str() != "speed")
        .cloned()
        .collect();
    let targets = if let Some(n) = speed {
        Stats::from([("speed".into(), n)])
    } else {
        Stats::new()
    };
    let mut links = w.links(saved, &targets, &BTreeSet::new(), &optional)?;
    for (label, values) in &d.variants {
        let mut v = w.clone();
        for (key, n) in values {
            if !edit.minimums.contains_key(key)
                && *n > w.minimums.get(key).copied().unwrap_or_default()
            {
                v.minimums.insert(key.clone(), *n);
            }
        }
        if v.minimums != w.minimums {
            v.price = None;
            if let Some(url) = v
                .links(None, &Stats::new(), &overridden, &BTreeSet::new())?
                .url
                && Some(&url) != links.url.as_ref()
            {
                links.variants.insert(
                    label.clone(),
                    Variant {
                        url,
                        minimums: v.minimums,
                    },
                );
            }
        }
    }
    // With no optional roll to relax, offer a separately labeled lower ceiling.
    if links.compromise_url.is_none()
        && let Some(price) = &w.price
        && price.max > 0.
    {
        let mut cheaper = w.clone();
        cheaper.price = Some(Ceiling {
            unit: price.unit.clone(),
            max: price.max * 0.5,
        });
        links.compromise_url = cheaper
            .links(None, &Stats::new(), &BTreeSet::new(), &BTreeSet::new())?
            .budget_url;
    }
    Ok(Search {
        window: w,
        links,
        compatible_types: types.to_vec(),
        priorities: d.priorities.clone(),
        faster_boots_min: speed,
    })
}
pub fn searches(s: &Snapshot, plan: &Plan, budget: &Budget) -> Result<Searches> {
    let layout = super::check_slots(s, &plan.slots)?;
    let a = &plan.assisted;
    a.validate(&layout, &s.league, &plan.slots)?;
    let mut out = Searches {
        level_changed: a.level.is_some_and(|l| l != layout.level),
        created_at: a.created_at.clone(),
        ..Default::default()
    };
    for slot in &plan.slots {
        let d = a.defaults.get(slot).cloned().unwrap_or_default();
        let edit = a.edits.get(slot).cloned().unwrap_or_default();
        let item = layout.slot(slot).and_then(|v| Item::parse(v).ok());
        let types = compatible(slot, &layout);
        let category = edit
            .category
            .clone()
            .or(d.category.clone())
            .unwrap_or_else(|| analysis::category(slot, item.as_ref()));
        let mut w = Window::current(&s.league, &category, layout.level);
        w.minimums = d.minimums.clone();
        w.base = edit.base.clone();
        w.rarity = edit.rarity.clone();
        for (k, v) in &edit.minimums {
            if let Some(n) = v {
                w.minimums.insert(k.clone(), *n);
            } else {
                w.minimums.remove(k);
            }
        }
        let limit = money::number(budget.ceiling());
        w.price = Some(Ceiling {
            unit: budget.unit.clone(),
            max: edit.max_price.map_or(limit, |n| limit.min(n)),
        });
        let speed =
            (slot == "Boots").then(|| item.as_ref().map_or(1., |i| (i.stat("speed") + 1.).max(1.)));
        if let Some(level) = a.future_level.filter(|n| *n > layout.level) {
            out.future.insert(
                slot.clone(),
                window(
                    w.future(level)?,
                    &d,
                    &edit,
                    edit.future_url.as_deref(),
                    &types,
                    speed,
                )?,
            );
        }
        out.current.insert(
            slot.clone(),
            window(w, &d, &edit, edit.url.as_deref(), &types, speed)?,
        );
    }
    Ok(out)
}
