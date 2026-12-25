use super::pool::{View, endpoint};
use crate::{
    catalog::Affix,
    character_loot,
    gear::{self, ResultRow},
    item::{self, Item},
    optimizer::fit::{self, Fit},
    profiles::Profile,
    score,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct Trial {
    pub modifier: Affix,
    pub variants: [Item; 2],
    pub points: [Option<f64>; 2],
    pub expected: [f64; 2],
}
impl Trial {
    pub fn detail(&self) -> Value {
        let mut out = json!(self.modifier);
        out["points_low"] = json!(self.points[0]);
        out["points_high"] = json!(self.points[1]);
        out["estimate_low"] = json!(self.expected[0]);
        out["estimate_high"] = json!(self.expected[1]);
        out
    }
}
pub fn variants(
    item: &Item,
    view: &View,
    profile: &Profile,
    rules: &score::Rules,
) -> Result<Vec<Trial>> {
    let mut families = BTreeMap::<String, Trial>::new();
    let raw = item::without_sockets(&item.raw);
    let raw = if view.guaranteed_modifier.is_some() {
        let mut lines = raw.lines().map(str::to_owned).collect::<Vec<_>>();
        let i = lines
            .iter()
            .position(|v| v.trim() == "Rarity: Magic")
            .context("Expected Magic equipment")?;
        lines[i] = "Rarity: Rare".into();
        lines[i + 1] = format!("Projected Item\n{}", item.base);
        lines.join("\n")
    } else {
        raw
    };
    for m in &view.possible {
        if m.effect.is_empty() {
            continue;
        }
        let make = |high| Item::parse(&format!("{}\n{}", raw, endpoint(&m.effect, high)));
        let variants = [make(false)?, make(true)?];
        let expected = variants
            .each_ref()
            .map(|v| profile.score(&fit::delta(&item.stats, &v.stats, true), false));
        if expected[1] <= 0. && view.guaranteed_modifier.is_none() {
            continue;
        }
        if families
            .get(&m.family)
            .is_some_and(|earlier| earlier.expected >= expected)
        {
            continue;
        }
        let points = variants.each_ref().map(|v| score::grade(v, rules).points);
        families.insert(
            m.family.clone(),
            Trial {
                modifier: m.clone(),
                variants,
                points,
                expected,
            },
        );
    }
    let mut trials = families.into_values().collect::<Vec<_>>();
    trials.sort_by(|a, b| {
        b.expected[0]
            .total_cmp(&a.expected[0])
            .then(b.expected[1].total_cmp(&a.expected[1]))
    });
    Ok(trials)
}
#[derive(Clone, Serialize)]
pub struct Outcome {
    pub fit: Fit,
    pub delta: item::Stats,
    pub additional_delta: Option<item::Stats>,
    pub additional_fit: Option<Fit>,
    pub points: Option<f64>,
    pub losses: Vec<String>,
    pub warnings: Vec<String>,
}
impl Outcome {
    pub fn qualifying(&self) -> bool {
        let gain = |f: &Fit| {
            f.deficits.is_empty()
                && f.unknown_minimums.is_empty()
                && f.score > 0.
                && f.measured_score > Some(0.)
                && f.dps_delta >= Some(0.)
        };
        gain(&self.fit) && self.additional_fit.as_ref().is_some_and(gain)
    }
    pub fn evaluate(
        p: &Profile,
        row: &ResultRow,
        control: Option<&ResultRow>,
        points: Option<f64>,
    ) -> Result<Self> {
        ensure!(
            row.usable(),
            "{}",
            row.excluded.clone().unwrap_or_else(|| row.unmet.join(", "))
        );
        let fit = character_loot::metrics(p, row)?;
        let delta = if row.after.is_some() {
            row.delta.clone()
        } else {
            row.added.clone()
        };
        let mut out = Self {
            fit,
            delta,
            additional_delta: None,
            additional_fit: None,
            points,
            losses: row.lost.clone(),
            warnings: row.warnings.clone(),
        };
        if let Some(b) = control {
            ensure!(
                b.usable() && b.before == row.before && b.after.is_some() == row.after.is_some(),
                "Craft control failed or changed"
            );
            let extra = fit::delta(&b.added, &row.added, true);
            let measure = b.after.as_ref().zip(row.after.as_ref());
            let estimate;
            let totals = if let Some(stats) = &row.after {
                &stats.values
            } else {
                estimate = fit::project(&p.baseline, &row.added);
                &estimate
            };
            let comparable = b.comparable_dps && row.comparable_dps;
            let incremental =
                fit::evaluate_comparison(p, &extra, measure, totals, &p.minimums, comparable)?;
            out.additional_fit = Some(incremental);
            out.additional_delta = Some(measure.map_or(extra, |(x, y)| {
                gear::difference(x, y, comparable && gear::same_skill(x, y))
            }));
        }
        Ok(out)
    }
}
