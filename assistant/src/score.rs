//! Intrinsic grades. Prices and character-specific deltas never enter the score.
use crate::item::{Item, Stats};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub dump_below: f64,
    pub keep: f64,
    pub stats: BTreeMap<String, [f64; 2]>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dump_below: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<f64>,
    #[serde(default)]
    pub stats: BTreeMap<String, [f64; 2]>,
}
pub type Rules = BTreeMap<String, Rule>;
pub type Edits = BTreeMap<String, Edit>;
pub static DEFAULTS: LazyLock<Rules> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/rules.json")).unwrap());
pub fn apply(edits: &Edits) -> Result<Rules> {
    let mut rules = DEFAULTS.clone();
    for (name, edit) in edits {
        let rule = rules.get_mut(name).context("Unknown item type")?;
        if let Some(low) = edit.dump_below {
            rule.dump_below = low
        }
        if let Some(high) = edit.keep {
            rule.keep = high
        }
        ensure!(
            rule.dump_below >= 0. && rule.dump_below <= rule.keep && rule.keep <= 100.,
            "Require 0 ≤ dump cutoff ≤ keep cutoff ≤ 100"
        );
        for (k, [target, cap]) in &edit.stats {
            ensure!(
                rule.stats.contains_key(k)
                    && target.is_finite()
                    && *target > 0.
                    && (0.0..=100.0).contains(cap),
                "Expected a known stat, positive target and 0–100 points"
            );
            rule.stats.insert(k.clone(), [*target, *cap]);
        }
    }
    Ok(rules)
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Part {
    pub value: f64,
    pub target: f64,
    pub cap: f64,
    pub points: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Grade {
    #[serde(rename = "type")]
    pub kind: String,
    pub points: Option<f64>,
    pub band: String,
    pub keep: Option<f64>,
    pub dump_below: Option<f64>,
    pub parts: BTreeMap<String, Part>,
    pub unweighted: Vec<String>,
    pub unknown_lines: usize,
    pub utility: Vec<String>,
}
pub fn grouped(stats: &Stats) -> Stats {
    let mut totals = Stats::new();
    for (k, v) in stats {
        let key = match k.as_str() {
            "fire" | "cold" | "lightning" => "elemental_res",
            "strength" | "dexterity" | "intelligence" => "attributes",
            "melee" => "skill_levels",
            s => s,
        };
        *totals.entry(key.into()).or_default() += v;
    }
    totals
}
fn round(n: f64) -> f64 {
    (n * 100.).round_ties_even() / 100.
}
pub fn score(totals: &Stats, rule: &Rule) -> (f64, BTreeMap<String, Part>) {
    let mut points = 0.;
    let mut parts = BTreeMap::new();
    for (k, [target, cap]) in &rule.stats {
        let mut amount = totals.get(k).copied().unwrap_or_default();
        if k == "skill_levels" && !rule.stats.contains_key("projectile_levels") {
            amount += totals.get("projectile_levels").copied().unwrap_or_default();
        }
        if amount <= 0. || *cap == 0. {
            continue;
        }
        let n = round(*cap * (amount / target).min(1.));
        points += n;
        parts.insert(
            k.clone(),
            Part {
                value: amount,
                target: *target,
                cap: *cap,
                points: n,
            },
        );
    }
    (round(points).min(100.), parts)
}
pub fn grade(item: &Item, rules: &Rules) -> Grade {
    let mut grade = Grade {
        kind: item.kind.clone(),
        band: "unrated".into(),
        ..Grade::default()
    };
    let Some(rule) = rules.get(&item.kind) else {
        return grade;
    };
    if item.rarity == "Unique" || item.restricted("Unidentified") {
        return grade;
    }
    let totals = grouped(&item.stats);
    let (points, parts) = score(&totals, rule);
    grade.band = if points >= rule.keep {
        "keep"
    } else if points < rule.dump_below {
        "dump"
    } else {
        "review"
    }
    .into();
    grade.points = Some(points);
    grade.parts = parts;
    grade.keep = Some(rule.keep);
    grade.dump_below = Some(rule.dump_below);
    grade.unweighted = totals
        .keys()
        .filter(|k| {
            !rule.stats.contains_key(*k)
                && !(k.as_str() == "projectile_levels" && rule.stats.contains_key("skill_levels"))
        })
        .cloned()
        .collect();
    for r in &item.rolls {
        match &r.values {
            None => grade.unknown_lines += 1,
            Some(v) if v.is_empty() => grade.utility.push(r.line.clone()),
            _ => {}
        }
    }
    grade
}
