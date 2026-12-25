use super::assessment::ResultRow;
use crate::{
    money,
    plans::{Plan, filters::Searches, queue},
    snapshots::Snapshot,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::merit::Merit;
fn rank(row: &ResultRow) -> Merit<'_, super::assessment::Swaps> {
    Merit {
        score: row.score,
        cost: row.cost.cost,
        key: &row.swaps,
    }
}
fn overall(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    rank(a).overall(&rank(b))
}
fn cheapest(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    rank(a).cheapest(&rank(b))
}
fn value(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    rank(a).value(&rank(b))
}
fn nearest(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    let (a1, a2) = a.gap();
    let (b1, b2) = b.gap();
    a1.cmp(&b1)
        .then(a2.total_cmp(&b2))
        .then_with(|| overall(a, b))
}
fn damage(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    b.fit
        .dps_delta
        .unwrap_or_default()
        .total_cmp(&a.fit.dps_delta.unwrap_or_default())
        .then_with(|| cheapest(a, b))
}
fn attach(row: &ResultRow, links: &Value) -> Value {
    let mut out = json!(row);
    let mut urls = json!({});
    for (slot, id) in &row.swaps {
        if let Some(link) = links.get(id) {
            urls[slot] = link.clone();
        }
    }
    out["trade_links"] = urls;
    out["deficits"] = json!(row.fit.deficits);
    out["unknown"] = json!(row.fit.unknown_minimums);
    out["availability_verified"] = json!(false);
    out
}
fn rankings(rows: &[&ResultRow], links: &Value, selected: &mut Selection) -> Value {
    let mut best = |rank: fn(&&ResultRow, &&ResultRow) -> std::cmp::Ordering| {
        rows.iter()
            .copied()
            .min_by(rank)
            .map(|r| selected.show(r, links))
    };
    json!({"best_overall":best(overall),"best_value":best(value),"cheapest":best(cheapest)})
}
fn cheaper(
    rows: &[&ResultRow],
    best: &ResultRow,
    links: &Value,
    selected: &mut Selection,
) -> Vec<Value> {
    let options = rows
        .iter()
        .copied()
        .filter(|r| r.cost.cost < best.cost.cost)
        .collect::<Vec<_>>();
    let Some(low) = options.iter().copied().min_by(cheapest) else {
        return vec![];
    };
    let high = options.iter().copied().min_by(overall).unwrap();
    let mut chosen = vec![low];
    if !std::ptr::eq(high, low) {
        chosen.push(high);
    }
    if let Some(d) = options
        .iter()
        .copied()
        .filter(|r| r.fit.dps_delta > Some(0.))
        .min_by(damage)
        && !chosen.iter().any(|r| std::ptr::eq(*r, d))
    {
        chosen.push(d);
    } else if let Some(mid) = options
        .into_iter()
        .filter(|r| {
            r.cost.cost > low.cost.cost && r.cost.cost < high.cost.cost && r.score > low.score
        })
        .min_by(value)
    {
        chosen.push(mid);
    }
    chosen.sort_by(cheapest);
    chosen
        .into_iter()
        .map(|r| {
            let mut v = selected.show(r, links);
            v["saved"] = json!(best.cost.cost - r.cost.cost);
            v["basis"] = json!(if best.verified { "PoB2" } else { "estimate" });
            let mut a = best.end.delta.clone();
            let mut b = r.end.delta.clone();
            if let (Some(a1), Some(b1)) = (&best.simulation, &r.simulation) {
                for k in a1.before.values.keys().filter(|k| {
                    a1.after.values.contains_key(*k)
                        && b1.before.values.contains_key(*k)
                        && b1.after.values.contains_key(*k)
                }) {
                    if k == "dps" && (best.fit.dps_delta.is_none() || r.fit.dps_delta.is_none()) {
                        continue;
                    }
                    a.entry(k.clone()).or_default();
                    b.entry(k.clone()).or_default();
                }
            }
            v["delta"] = json!(r.end.delta);
            v["versus_best"] = json!(super::fit::delta(&a, &b, !best.verified));
            v["runes"] = json!(r.end.runes);
            v
        })
        .collect()
}
/// Identity travels with the actual winners. Rendering, formatting and
/// display truncation cannot silently change the live recheck queue.
#[derive(Default)]
pub(super) struct Selection {
    pub view: Value,
    pub ids: BTreeSet<(String, String)>,
}
impl Selection {
    fn show(&mut self, row: &ResultRow, links: &Value) -> Value {
        self.ids.extend(
            row.swaps
                .iter()
                .map(|(slot, id)| (slot.clone(), id.clone())),
        );
        attach(row, links)
    }
}
pub(super) fn qualifies(r: &ResultRow, control: &ResultRow, layouts: bool) -> bool {
    r.qualifies && r.changed && (r.fit.improvement() || layouts && !control.qualifies)
}
fn provisional(r: &ResultRow) -> bool {
    r.unmet.is_empty()
        && !r.unverified_minimums.is_empty()
        && r.fit.deficits.is_empty()
        && r.score > 0.
}
fn mapping(a: &&ResultRow, b: &&ResultRow) -> std::cmp::Ordering {
    b.speed().total_cmp(&a.speed()).then_with(|| overall(a, b))
}
/// Discard bulky per-simulation results once their reporting objectives are
/// known. Preserve the best score and DPS for *each price* since the winning
/// price (and with it the set of cheaper alternatives) can still change.
pub(super) fn retain_leaders(
    rows: &mut Vec<ResultRow>,
    control: &ResultRow,
    limit: usize,
    layouts: bool,
) {
    use std::collections::BTreeMap;
    type Rank = fn(&&ResultRow, &&ResultRow) -> std::cmp::Ordering;
    let mut keep = BTreeSet::new();
    let mut qualified = (0..rows.len())
        .filter(|&i| qualifies(&rows[i], control, layouts))
        .collect::<Vec<_>>();
    qualified.sort_by(|&i, &j| overall(&&rows[i], &&rows[j]));
    keep.extend(qualified.iter().take(limit).copied());
    let mut best = BTreeMap::new();
    let mut gain = BTreeMap::new();
    for &i in &qualified {
        let r = &rows[i];
        best.entry(r.cost.cost).or_insert(i);
        if r.fit.dps_delta > Some(0.) {
            let slot = gain.entry(r.cost.cost).or_insert(i);
            if damage(&r, &&rows[*slot]).is_lt() {
                *slot = i
            }
        }
    }
    keep.extend(best.into_values());
    keep.extend(gain.into_values());
    let mut one = |eligible: &dyn Fn(&ResultRow) -> bool, rank: Rank| {
        if let Some(i) = (0..rows.len())
            .filter(|&i| eligible(&rows[i]))
            .min_by(|&i, &j| rank(&&rows[i], &&rows[j]))
        {
            keep.insert(i);
        }
    };
    for rank in [overall as Rank, cheapest, value] {
        one(&provisional, rank);
    }
    one(&|r| qualifies(r, control, layouts), value);
    one(
        &|r| qualifies(r, control, layouts) && r.speed() > 0.,
        mapping,
    );
    one(&|r| r.swaps.is_empty(), nearest);
    one(&|r| r.cost.cost.is_zero(), nearest);
    one(&|_| true, nearest);
    let mut i = 0;
    rows.retain(|_| {
        i += 1;
        keep.contains(&(i - 1))
    });
}
pub(super) fn recommendations(
    rows: &[ResultRow],
    control: &ResultRow,
    links: &Value,
    limit: usize,
    layouts: bool,
    total: usize,
) -> Selection {
    let mut selected = Selection::default();
    let mut qualified = rows
        .iter()
        .filter(|r| qualifies(r, control, layouts))
        .collect::<Vec<_>>();
    qualified.sort_by(overall);
    let mut best = rankings(&qualified, links, &mut selected);
    let cheaper = qualified.first().map_or_else(Vec::new, |winner| {
        cheaper(&qualified, winner, links, &mut selected)
    });
    let provisional = rows.iter().filter(|r| provisional(r)).collect::<Vec<_>>();
    let gain = qualified
        .iter()
        .copied()
        .filter(|r| r.fit.dps_delta > Some(0.))
        .min_by(damage)
        .map(|r| selected.show(r, links));
    let top = qualified
        .iter()
        .take(limit)
        .map(|r| {
            let mut view = selected.show(r, links);
            view["simulated_delta"] = json!(r.simulation.as_ref().map(|sim| &sim.delta));
            view
        })
        .collect::<Vec<_>>();
    if layouts {
        best["damage"] = json!(&gain);
        best["mapping"] = json!(
            qualified
                .iter()
                .copied()
                .filter(|r| r.speed() > 0.)
                .min_by(mapping)
                .map(|r| selected.show(r, links))
        );
    }
    let all = || std::iter::once(control).chain(rows);
    let optimized = all()
        .filter(|r| r.swaps.is_empty())
        .min_by(nearest)
        .map(|r| attach(r, links));
    let owned = all()
        .filter(|r| r.cost.cost.is_zero())
        .min_by(nearest)
        .map(|r| attach(r, links));
    let near = all()
        .min_by(nearest)
        .filter(|r| !r.qualifies)
        .map(|r| attach(r, links));
    selected.view = json!({"recommendations":best,"cheaper_alternatives":cheaper,"best_dps_gain":gain,"provisional":rankings(&provisional,links,&mut Selection::default()),
        "top_combinations":top,"current_optimized":optimized,"owned_first":owned,"nearest_shortfall":near,
        "no_change":attach(control,links),"qualifying":total,
        "max_saving":qualified.first().zip(qualified.iter().copied().min_by(cheapest)).map(|(a,b)|money::number(a.cost.cost-b.cost.cost))});
    selected
}
pub(super) fn finish(
    result: &mut Selection,
    plan: &Plan,
    s: &Snapshot,
    searches: &Searches,
    at: i64,
    fresh: bool,
) -> Result<()> {
    let out = &mut result.view;
    out["searches"] = json!(searches);
    out["market_queue"] = queue::build(plan, searches, at, fresh, &result.ids)?;
    out["character"] = json!(s.name);
    out["league"] = json!(s.league);
    out["availability_verified"] = json!(false);
    Ok(())
}
