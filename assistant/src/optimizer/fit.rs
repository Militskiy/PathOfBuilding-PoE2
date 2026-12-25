//! Apply manual preferences to measured changes where both sides exist.
//! Never charge the same offensive improvement to both a roll and DPS.
use crate::{
    engine, gear,
    item::Stats,
    profiles::{self, Profile},
};
use anyhow::{Result, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Measurement {
    pub before: engine::Provenance,
    pub after: engine::Provenance,
}
#[derive(Clone, Debug, Serialize)]
pub struct Fit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Measurement>,
    pub score: f64,
    pub measured_score: Option<f64>,
    pub contributions: Stats,
    pub deficits: Stats,
    pub unknown_minimums: Vec<String>,
    pub damage: &'static str,
    pub dps_delta: Option<f64>,
    pub dps_pct: Option<f64>,
    pub skill: Option<String>,
    pub weapon_set: Option<u32>,
    pub running_time_saved_fraction: Option<f64>,
    pub estimated_contributions: Vec<String>,
    pub losses: Stats,
}
impl Fit {
    pub fn improvement(&self) -> bool {
        self.score > 0. && self.deficits.is_empty() && self.unknown_minimums.is_empty()
    }
}
pub fn delta(before: &Stats, after: &Stats, estimate: bool) -> Stats {
    let mut changes = Stats::new();
    for (key, n) in after {
        let old = before.get(key);
        if (estimate || old.is_some()) && old.copied().unwrap_or_default() != *n {
            changes.insert(key.clone(), *n - old.copied().unwrap_or_default());
        }
    }
    if estimate {
        for (key, n) in before {
            if !after.contains_key(key) && *n != 0. {
                changes.insert(key.clone(), -*n);
            }
        }
    }
    changes
}
pub fn project(actual: &Stats, changes: &Stats) -> Stats {
    let mut out = actual.clone();
    for (key, n) in &mut out {
        *n += changes.get(key).copied().unwrap_or_default();
    }
    for key in crate::analysis::RESISTANCES {
        let uncapped = format!("{key}_uncapped");
        let Some(old) = actual.get(&uncapped).or_else(|| actual.get(key)) else {
            continue;
        };
        let now = old + changes.get(key).copied().unwrap_or_default();
        let max_key = format!("{key}_max");
        let cap = out.get(&max_key).copied().unwrap_or(75.);
        out.insert(uncapped, now);
        out.insert(max_key, cap);
        out.insert(format!("{key}_overcap"), (now - cap).max(0.));
        out.insert(key.into(), now.min(cap));
    }
    out
}
pub fn measured(a: &engine::Stats, b: &engine::Stats) -> Result<()> {
    ensure!(
        a.skill == b.skill
            && a.skill_id == b.skill_id
            && a.weapon_set == b.weapon_set
            && a.level == b.level,
        "PoB2 changed skill, weapon set or level"
    );
    ensure!(
        b.stat("spirit_unreserved").is_none_or(|v| v >= 0.),
        "Insufficient Spirit"
    );
    ensure!(
        a.skill_disabled.is_none() && b.skill_disabled.is_none(),
        "Selected skill is disabled"
    );
    Ok(())
}
pub fn evaluate(
    profile: &Profile,
    item_delta: &Stats,
    measure: Option<(&engine::Stats, &engine::Stats)>,
    totals: &Stats,
    floors: &Stats,
) -> Result<Fit> {
    evaluate_comparison(profile, item_delta, measure, totals, floors, true)
}
pub(crate) fn evaluate_comparison(
    profile: &Profile,
    item_delta: &Stats,
    measure: Option<(&engine::Stats, &engine::Stats)>,
    totals: &Stats,
    floors: &Stats,
    allow_damage: bool,
) -> Result<Fit> {
    let mut damage = None;
    let mut pct = None;
    let mut running = None;
    let mut values = item_delta.clone();
    let mut losses = item_delta.clone();
    if let Some((a, b)) = measure {
        measured(a, b)?;
        let comparable = allow_damage && gear::same_skill(a, b) && a.stat("dps") > Some(0.);
        let differences = gear::difference(a, b, comparable);
        values.extend(differences.clone());
        losses = differences;
        values.retain(|k, _| !profiles::offence(k));
        if comparable {
            damage = losses.get("dps").copied();
            pct = damage.map(|d| 100. * d / a.stat("dps").unwrap());
        }
        if let (Some(old), Some(new)) = (a.stat("speed"), b.stat("speed"))
            && old > -100.
            && new > -100.
        {
            running = Some(1. - (100. + old) / (100. + new));
        }
    }
    losses.retain(|_, n| *n < 0.);
    let mut contributions = Stats::new();
    let mut estimated = vec![];
    let mut measured_score = 0.;
    let round = |n: f64| (n * 1e6).round_ties_even() / 1e6;
    for (k, v) in values {
        let n = round(v * profile.weights.get(&k).copied().unwrap_or_default());
        if n == 0. {
            continue;
        }
        if measure.is_some_and(|(a, b)| a.stat(&k).is_some() && b.stat(&k).is_some()) {
            measured_score += n;
        } else {
            estimated.push(k.clone());
        }
        contributions.insert(k, n);
    }
    if let (Some(d), Some(p)) = (damage, pct) {
        let (k, n) = if let Some(weight) = profile.weights.get("dps") {
            ("dps", d * weight)
        } else {
            (
                "dps_pct",
                p * profile.weights.get("dps_pct").copied().unwrap_or(1.),
            )
        };
        contributions.insert(k.into(), round(n));
        measured_score += round(n);
    }
    let score = round(contributions.values().sum());
    ensure!(score.is_finite(), "Invalid score or weight");
    let mut deficits = Stats::new();
    let mut unknown_minimums = vec![];
    for (k, floor) in floors {
        match totals.get(k).filter(|_| allow_damage || k != "dps") {
            None => unknown_minimums.push(k.clone()),
            Some(v) if v < floor => {
                deficits.insert(k.clone(), floor - v);
            }
            _ => {}
        }
    }
    Ok(Fit {
        provenance: measure.and_then(|(a, b)| {
            Some(Measurement {
                before: a.provenance.clone()?,
                after: b.provenance.clone()?,
            })
        }),
        score,
        measured_score: measure.map(|_| round(measured_score)),
        contributions,
        deficits,
        unknown_minimums,
        dps_delta: damage,
        dps_pct: pct,
        damage: if damage.is_some() {
            "measured"
        } else {
            "unavailable"
        },
        skill: measure.map(|(b, _)| b.skill.clone()),
        weapon_set: measure.map(|(b, _)| b.weapon_set),
        running_time_saved_fraction: running,
        estimated_contributions: estimated,
        losses,
    })
}
