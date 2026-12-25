use super::{Action, Drop, Prefer};
use crate::{item::Item, score::grouped};

pub(super) fn advise(
    d: &mut Drop,
    item: &Item,
    tracked: Option<&str>,
    at: i64,
    drop_level: Option<u32>,
) {
    if item.salvage() {
        let sockets = item
            .sockets
            .count
            .map_or_else(|| "unknown sockets".into(), |n| format!("{n} sockets"));
        d.warnings.push(format!(
            "{}% quality, {sockets}. Check the salvage bench before disposal. Yield unknown.",
            item.quality
        ));
    }
    if !d.possible_previous_ids.is_empty() {
        d.warnings.push(format!(
            "This copy may follow IDs {}. Compare rolls to confirm.",
            d.possible_previous_ids
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(e) = d.evidence.first() {
        let mut notes = vec![];
        if e.scope == "base_only" {
            notes.push("Only the base matches. Rare rolls remain unpriced.")
        }
        if e.broader {
            notes.push("Broader comparison. Verify the differences.")
        }
        if e.wide_spread {
            notes.push("Wide spread. Check outliers.")
        }
        if e.estimate {
            notes.push("Estimate only. No verified listing.")
        }
        if at - e.observed >= crate::price::BALLPARK {
            notes.push("Expired sample. Recheck prices.")
        } else if e.stale {
            notes.push("Older than 15 minutes. Recheck before pricing.")
        }
        if e.ex_value.is_none() && !e.bands.is_empty() {
            notes.push("Missing current exchange rate.")
        }
        d.warnings.extend(notes.into_iter().map(str::to_owned));
    }
    if item.rarity == "Unique" && item.variant.is_none() {
        d.warnings
            .push("Identify the exact variant before applying a price.".into());
    }
    let (action, reason) = decide(d, item, tracked, at, drop_level);
    d.action = action;
    d.reason = reason;
}
fn decide(
    d: &Drop,
    item: &Item,
    tracked: Option<&str>,
    at: i64,
    drop_level: Option<u32>,
) -> (Action, String) {
    use Action::*;
    if !item.restricted.is_empty() {
        return (Review, item.restricted.join(", "));
    }
    if let Some(tab) = tracked {
        return (Review, format!("Already tracked in {tab}."));
    }
    if item.special {
        return (Review, "Special crafting modifier.".into());
    }
    if item.rarity != "Unique" && (item.kind.is_empty() || item.item_level.is_none()) {
        return (Review, "Unknown slot or incomplete item text.".into());
    }
    let high_base = item.rarity == "Normal"
        && item.item_level >= Some(70)
        && drop_level.map_or_else(
            || {
                item.requirements.level >= 65
                    || item.requirements.level == 0
                        && item
                            .rolls
                            .iter()
                            .any(|r| r.line.contains("increased Melee Strike Range"))
            },
            |level| level >= 65,
        );
    let keep = high_base || item.rarity == "Unique" || d.substats.band == "keep";
    // The local shortcut can still flag a standout on an independently protected
    // item during the remaining 24-hour ballpark window. It needs a fresh review.
    if keep && d.value(at).is_some_and(|e| e.stale && e.consistent()) {
        return (
            Sell,
            "Older comparable asks. Recheck before listing.".into(),
        );
    }
    if d.value(at).is_some_and(|e| e.sellable()) {
        return (
            Sell,
            "Consistent comparable asks. Verify before listing.".into(),
        );
    }
    if item.rarity == "Unique" {
        return (Keep, "Unique. Check the variant and rolls.".into());
    }
    if d.substats.band == "keep" {
        return (Keep, "Meets the keep threshold for this item type.".into());
    }
    if let Some(e) = d.value(at) {
        if e.status == "no_matches" {
            return (Review, "No matching asks. Demand is uncertain.".into());
        }
        if e.broader {
            return (
                Review,
                "Broader comparables only. Check differences.".into(),
            );
        }
        if e.wide_spread {
            return (Review, "Wide price spread. Check outliers.".into());
        }
        if e.stale {
            return (Review, "Recheck older asking prices.".into());
        }
        if !e.bands.is_empty() && !e.estimate {
            return (Review, "Sparse comparable asks. Check demand.".into());
        }
    }
    if item.rarity == "Normal" && item.item_level >= Some(70) {
        if high_base {
            return (
                Hold,
                "High-tier crafting base. Hold for a price check.".into(),
            );
        }
        if item.requirements.level == 0 {
            return (Review, "High item level with unknown base tier.".into());
        }
    }
    if d.substats.band != "dump" {
        return (Review, "Between the dump and keep thresholds.".into());
    }
    if let Some(flag) = item.potential() {
        return (Review, format!("{flag}. Check crafting or trade value."));
    }
    if item.salvage() {
        return (Review, "Check salvage for sockets or quality.".into());
    }
    if d.substats.unknown_lines > 0 {
        return (Review, "Unrecognized effects may change the grade.".into());
    }
    if !d.possible_previous_ids.is_empty() {
        return (
            Review,
            "Possible crafted version. Compare the rolls.".into(),
        );
    }
    if item.rarity != "Normal" {
        if d.substats.parts.is_empty() && item.stats.is_empty() && item.markers.is_empty() {
            return (Review, "No recognized rolls.".into());
        }
        let stats = grouped(&item.stats);
        let value = |k: &str| stats.get(k).copied().unwrap_or_default();
        if (value("spell_pct") >= 65. && value("cast_speed") >= 12.)
            || (value("physical_pct") >= 100.
                && (value("attack_speed") >= 12. || value("flat_physical") >= 20.))
            || (value("flat_elemental") >= 60. && value("attack_speed") >= 12.)
        {
            return (
                Review,
                "Distinctive damage combination. Check trade value.".into(),
            );
        }
        if d.preference == Prefer::Shards
            || d.preference == Prefer::Balanced && item.rarity == "Rare" && item.markers.len() >= 6
        {
            return (Disenchant, "Below cutoff. Shards preferred.".into());
        }
    }
    (Vendor, "Below the item-type cutoff.".into())
}
