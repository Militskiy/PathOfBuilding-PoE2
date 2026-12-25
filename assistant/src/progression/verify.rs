//! Reject drift in the selected skill, active gear, passive allocations and
//! previously supported gems. A socketed support must affect the chosen skill.
use super::choices::{Change, Step};
use crate::{
    build::Layout,
    engine::{Stats, progression::Reading},
    gear::{self, Scenario},
    item,
    optimizer::fit,
    profiles::Profile,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn requirements(stats: &Stats, extra: &item::Stats) -> Result<()> {
    for key in ["strength", "dexterity", "intelligence"] {
        let required = stats
            .stat(&format!("required_{key}"))
            .unwrap_or_default()
            .max(extra.get(key).copied().unwrap_or_default());
        if required > 0. {
            let value = stats
                .stat(key)
                .with_context(|| format!("Missing {key} evidence"))?;
            ensure!(
                value >= required,
                "Requires {required} {key}, would have {value}"
            );
        }
    }
    ensure!(
        stats.stat("spirit_unreserved").is_none_or(|v| v >= 0.),
        "Insufficient Spirit"
    );
    for key in ["mana", "life"] {
        if let (Some(cost), Some(pool)) = (
            stats.stat(&format!("{key}_cost")),
            stats
                .stat(&format!("{key}_unreserved"))
                .or_else(|| stats.stat(key)),
        ) {
            ensure!(
                cost <= pool && (key != "life" || cost < pool),
                "Skill cost would exceed available {key}"
            )
        }
    }
    Ok(())
}
pub fn validate(r: &Reading, layout: &Layout) -> Result<()> {
    let s = &r.stats;
    let p = &r.progress;
    let skill = layout
        .main_skill()
        .context("Select an enabled main skill first")?;
    ensure!(
        s.level == layout.level && s.weapon_set == layout.weapon_set,
        "Calculator changed the projected level or weapon set"
    );
    ensure!(
        s.skill.eq_ignore_ascii_case(&skill.name) && p.group == layout.main,
        "Calculator selected a different skill or group"
    );
    ensure!(s.skill_disabled.is_none(), "Selected skill is disabled");
    ensure!(
        p.required_level <= s.level,
        "{} requires level {}",
        p.required_by.as_ref().unwrap_or(&s.skill),
        p.required_level
    );
    let active = layout
        .gear
        .iter()
        .filter(|(k, _)| s.active_slots.contains_key(*k))
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect::<BTreeMap<_, _>>();
    let unmet = gear::requirements(&active, layout.level, Some(s));
    ensure!(unmet.is_empty(), "{}", unmet.join(", "));
    requirements(s, &item::Stats::new())
}
pub fn consistent(a: &Reading, b: &Reading, step: Option<&Step>) -> Result<()> {
    let (x, y) = (&a.stats, &b.stats);
    let (p, q) = (&a.progress, &b.progress);
    ensure!(
        x.skill == y.skill
            && x.skill_id == y.skill_id
            && x.weapon_set == y.weapon_set
            && p.group == q.group
            && p.gem_id == q.gem_id
            && p.tree_version == q.tree_version,
        "Calculator changed the skill, gem, weapon set or tree"
    );
    ensure!(
        p.supported.keys().all(|k| q.supported.contains_key(k)),
        "Change disabled an existing support"
    );
    ensure!(
        p.allocated
            .iter()
            .all(|(k, v)| q.allocated.get(k) == Some(v)),
        "Change dropped an allocated passive"
    );
    ensure!(
        x.active_slots
            .keys()
            .all(|k| y.active_slots.contains_key(k)),
        "Change disabled equipped gear"
    );
    let change = step.map(|s| &s.change);
    if !matches!(change, Some(Change::Gem(_))) {
        ensure!(
            p.gem_level == q.gem_level,
            "Unexpected base gem level change"
        )
    }
    if !matches!(change, Some(Change::Passive { .. })) {
        ensure!(
            p.allocated == q.allocated,
            "Unexpected passive allocation change"
        )
    }
    if !matches!(change, Some(Change::Support(_))) {
        ensure!(
            p.support_count == q.support_count,
            "Unexpected socket count change"
        )
    }
    match change {
        Some(Change::Gear { slot, item, .. }) => {
            if let Some(reason) =
                gear::validate_swap(y, &Scenario::single("progress", slot, &item.raw))
            {
                anyhow::bail!(reason)
            }
        }
        Some(Change::Gem(level)) => ensure!(
            q.gem_level == Some(*level),
            "Gem upgrade did not take effect"
        ),
        Some(Change::Support(Some(g))) => ensure!(
            q.support_count == p.support_count + 1 && q.supported.contains_key(&g.gem_id),
            "Support did not apply to the selected skill"
        ),
        Some(Change::Passive {
            root: Some(root),
            path,
            ..
        }) => {
            ensure!(
                p.allocated.contains_key(&root.to_string()),
                "Path does not start on an allocated node"
            );
            ensure!(
                q.points_used == p.points_used + path.len()
                    && q.allocated.len() == p.allocated.len() + path.len(),
                "Wrong number of passive points applied"
            );
            for node in path {
                let value = q
                    .allocated
                    .get(&node.id.to_string())
                    .context("Missing new passive allocation")?;
                if let Some(attribute) = &node.attribute {
                    ensure!(
                        value
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(attribute)),
                        "Wrong attribute allocated at {}",
                        node.id
                    )
                }
            }
        }
        Some(_) => anyhow::bail!("Incomplete progression evidence"),
        None => (),
    }
    if let Some(step) = step {
        requirements(y, &step.requires)?
    }
    Ok(())
}
pub fn changes(a: &Stats, b: &Stats) -> item::Stats {
    let mut out = gear::difference(a, b, gear::same_skill(a, b) && a.stat("dps") > Some(0.));
    out.retain(|_, v| v.abs() > 1e-8);
    out
}
pub fn facts(stats: &Stats) -> Value {
    let mut result = json!(stats);
    for key in ["slots", "active_slots", "item_levels"] {
        result.as_object_mut().unwrap().remove(key);
    }
    result
}
pub fn score(
    row: &mut Value,
    profile: &Profile,
    step: &Step,
    actual: (&Stats, &Stats),
    bare: (&Stats, &Stats),
) -> Result<f64> {
    let full = fit::evaluate(
        profile,
        &Default::default(),
        Some(actual),
        &actual.1.values,
        &profile.minimums,
    )?;
    let plain = fit::evaluate(
        profile,
        &step.estimate,
        Some(bare),
        &bare.1.values,
        &profile.minimums,
    )?;
    let gains = changes(actual.0, actual.1);
    row["expected_gains"] = json!(changes(bare.0, bare.1));
    row["fit"] = json!(plain);
    row["skill"] = json!(bare.1.skill);
    row["confidence"] = json!("measured");
    row["losses"] = json!(full.losses);
    if let (Some(cost), Some(regen)) = (
        actual.1.stat("mana_cost_per_second"),
        actual.1.stat("mana_regen"),
    ) {
        row["mana_above_regen_per_second"] =
            json!(((cost - regen).max(0.) * 100000.).round() / 100000.);
    }
    let tradeoffs = gains
        .iter()
        .filter(|(k, v)| {
            if k.starts_with("required_") || k.contains("_cost") {
                **v > 0.
            } else {
                **v < 0.
            }
        })
        .collect::<BTreeMap<_, _>>();
    row["tradeoffs"] = json!(tradeoffs);
    if matches!(step.change, Change::Gear { .. }) {
        row["as_equipped"] = json!(gains);
        row["sockets"] = json!("ignored on both sides for expected_gains");
        row["lost_effects"] = json!(
            step.estimate
                .iter()
                .filter(|(_, v)| **v < 0.)
                .collect::<BTreeMap<_, _>>()
        );
        ensure!(
            full.measured_score > Some(0.),
            "No positive measured gain with the sockets as supplied"
        )
    }
    ensure!(
        full.deficits.is_empty() && full.unknown_minimums.is_empty(),
        "Final equipment misses a profile minimum or lacks evidence"
    );
    ensure!(
        full.measured_score >= Some(0.) && plain.measured_score >= Some(0.),
        "Change scores below current build"
    );
    plain.measured_score.context("No measured score")
}
