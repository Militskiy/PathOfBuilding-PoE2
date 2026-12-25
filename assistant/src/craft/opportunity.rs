//! Conditional one-affix projections for the item, stash and loot reports.
//! The dedicated craft command also checks the character and the material cost.
use super::{
    Method,
    pool::{self, Count},
};
use crate::{
    catalog::Affix,
    item::{self, Item, Stats},
    score::{self, Grade, Rule, Rules},
};
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub side: String,
    pub family: String,
    pub effect: String,
    pub required_ilvl: u32,
    pub points_low: f64,
    pub points_high: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_reaches_keep: Option<String>,
    #[serde(default, skip_serializing_if = "Stats::is_empty")]
    pub resistance_loss_offset: Stats,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prospect {
    pub status: String,
    pub reason: String,
    pub evidence: String,
    pub occupied: Count,
    pub open: Count,
    pub blocked_groups: BTreeSet<String>,
    pub matches: Vec<Vec<String>>,
    pub promising: bool,
    pub targets: Vec<Target>,
    pub families_to_keep: usize,
}
fn rank(a: &Target, b: &Target) -> std::cmp::Ordering {
    b.points_low
        .total_cmp(&a.points_low)
        .then(b.points_high.total_cmp(&a.points_high))
        .then(a.required_ilvl.cmp(&b.required_ilvl))
}
fn project(m: &Affix, item: &Item, rule: &Rule, delta: Option<&Stats>) -> Option<Target> {
    if m.effect.is_empty() {
        return None;
    }
    let mut scores = [0., 0.];
    let mut offset = Stats::new();
    for (i, high) in [false, true].into_iter().enumerate() {
        let mut totals = item.stats.clone();
        for line in pool::endpoint(&m.effect, high).lines() {
            for (key, n) in item::values(line)? {
                if !high
                    && crate::analysis::RESISTANCES.contains(&key.as_str())
                    && n > 0.
                    && let Some(loss) = delta.and_then(|v| v.get(&key)).filter(|&&v| v < 0.)
                {
                    offset.insert(key.clone(), n.min(-loss));
                }
                *totals.entry(key).or_default() += n;
            }
        }
        scores[i] = score::score(&score::grouped(&totals), rule).0;
    }
    Some(Target {
        side: m.kind.clone(),
        family: m.family.clone(),
        effect: m.effect.clone(),
        required_ilvl: m.level,
        points_low: scores[0].min(scores[1]),
        points_high: scores[0].max(scores[1]),
        also_reaches_keep: None,
        resistance_loss_offset: offset,
    })
}
pub fn assess(
    item: &Item,
    db: Option<&Connection>,
    grade: &Grade,
    rules: &Rules,
    delta: Option<&Stats>,
) -> Result<Prospect> {
    let mut resolved;
    let item = if item.rarity == "Magic" && db.is_some() {
        resolved = item.clone();
        pool::base(&mut resolved, db, None)?;
        &resolved
    } else {
        item
    };
    let v = pool::resolve(item, db, Method::Ordinary)?;
    let mut report = Prospect {
        status: v.status.into(),
        reason: v.reason,
        evidence: v.evidence.into(),
        occupied: v.occupied,
        open: v.open,
        blocked_groups: v.blocked_groups,
        matches: v.matches,
        promising: false,
        targets: vec![],
        families_to_keep: 0,
    };
    let (Some(rule), Some(points)) = (rules.get(&grade.kind), grade.points) else {
        return Ok(report);
    };
    let mut best = BTreeMap::<String, Target>::new();
    let mut hits = BTreeMap::<String, Target>::new();
    for m in v.possible {
        let Some(t) = project(&m, item, rule, delta) else {
            continue;
        };
        if t.points_high <= points && t.resistance_loss_offset.is_empty() {
            continue;
        }
        if grade.band != "keep"
            && t.points_low >= rule.keep
            && hits
                .get(&m.family)
                .is_none_or(|r| r.required_ilvl > m.level)
        {
            hits.insert(m.family.clone(), t.clone());
        }
        if best.get(&m.family).is_none_or(|r| rank(&t, r).is_lt()) {
            best.insert(m.family, t);
        }
    }
    report.families_to_keep = hits.len();
    report.promising = !hits.is_empty() && (grade.parts.len() >= 2 || points >= rule.keep / 2.);
    for (family, t) in hits {
        if let Some(b) = best.get_mut(&family)
            && b.effect != t.effect
        {
            b.also_reaches_keep = Some(t.effect);
        }
    }
    let mut sorted = best.into_values().collect::<Vec<_>>();
    sorted.sort_by(rank);
    let offset = |r: &Target| r.resistance_loss_offset.values().sum::<f64>();
    for side in ["prefix", "suffix"] {
        report
            .targets
            .extend(sorted.iter().filter(|r| r.side == side).take(2).cloned());
    }
    if let Some(repair) = sorted.iter().max_by(|a, b| offset(a).total_cmp(&offset(b)))
        && offset(repair) > 0.
        && !report.targets.contains(repair)
    {
        report.targets.push(repair.clone())
    }
    report.targets.sort_by(rank);
    Ok(report)
}
