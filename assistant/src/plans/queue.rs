//! One job per effective query. Selected offers may save a repeat lookup,
//! but never establish a count or remove a finalist's live recheck.
use super::{Check, Plan, filters::Searches};
use crate::{
    storage,
    trade::{self, links::RECHECK_TTL},
};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Ready,
    Deferred,
    Skipped,
}
#[derive(Debug, Serialize)]
struct Job {
    key: String,
    url: String,
    targets: Vec<Value>,
    reason: &'static str,
    #[serde(skip)]
    stage: Stage,
    #[serde(skip_serializing_if = "Option::is_none")]
    observation: Option<Value>,
}
fn observations(plan: &Plan, at: i64) -> Result<BTreeMap<String, Value>> {
    let mut rows = plan
        .market_checks
        .iter()
        .filter(|(_, r)| r.fresh(at))
        .map(|(k, r)| (k.clone(), json!(r)))
        .collect::<BTreeMap<_, _>>();
    for e in &plan.listings {
        if e.price.is_none() || e.issue(&plan.league, true).is_some() {
            continue;
        }
        let (Some(u), Some(t)) = (&e.trade_url, e.observed()) else {
            continue;
        };
        if !(0..RECHECK_TTL).contains(&at.saturating_sub(t)) {
            continue;
        }
        let row = rows
            .entry(trade::search_key(u, &plan.league)?)
            .or_insert_with(|| json!({"matches":null,"observed_at":e.observed_at}));
        if row["matches"] == 0 {
            if row["observed_at"]
                .as_str()
                .and_then(|v| storage::parse_time(v).ok())
                .is_some_and(|stamp| stamp >= t)
            {
                continue;
            }
            row["matches"] = Value::Null;
            row["observed_at"] = json!(e.observed_at);
        }
        if row.get("offers").is_none() {
            row["offers"] = json!([]);
        }
        row["offers"].as_array_mut().unwrap().push(
            json!({"id":e.id,"price":e.price,"slots":e.slots,"observed_at":e.observed_at,"url":u}),
        );
    }
    Ok(rows)
}
fn rechecks(plan: &Plan, finals: &BTreeSet<(String, String)>) -> Result<Vec<Value>> {
    let mut jobs = BTreeMap::new();
    for (slot, id) in finals {
        let Some(e) = plan.listings.iter().find(|e| e.id == *id) else {
            continue;
        };
        if e.issue(&plan.league, true).is_some() {
            continue;
        }
        let Some(url) = &e.trade_url else { continue };
        let key = trade::search_key(url, &plan.league)?;
        let job = jobs
            .entry(key.clone())
            .or_insert_with(|| json!({"key":key,"url":url,"offers":[]}));
        job["offers"].as_array_mut().unwrap().push(json!({"id":id,"slot":slot,
            "name":crate::item::Item::parse(&e.item)?.name,"price":e.price,"observed_at":e.observed_at}));
    }
    Ok(jobs.into_values().collect())
}
pub fn build(
    plan: &Plan,
    searches: &Searches,
    at: i64,
    fresh: bool,
    finals: &BTreeSet<(String, String)>,
) -> Result<Value> {
    let seen = if fresh {
        BTreeMap::new()
    } else {
        observations(plan, at)?
    };
    let mut jobs = vec![];
    let mut ids = BTreeMap::<String, usize>::new();
    for (window, slot, search) in searches.all() {
        let links = &search.links;
        let mut add =
            |url: &str, role: &str, stage: Stage, reason: &'static str| -> Result<String> {
                let key = trade::search_key(url, &plan.league)?;
                let n = *ids.entry(key.clone()).or_insert_with(|| {
                    jobs.push(Job {
                        key: key.clone(),
                        url: url.into(),
                        targets: vec![],
                        stage,
                        reason,
                        observation: None,
                    });
                    jobs.len() - 1
                });
                let job = &mut jobs[n];
                job.targets
                    .push(json!({"slot":slot,"window":window,"variant":role}));
                if stage < job.stage {
                    job.stage = stage;
                    job.reason = reason;
                }
                Ok(key)
            };
        let observed = if let Some(url) = &links.discovery_url {
            let key = add(
                url,
                "discovery",
                Stage::Ready,
                "Compare asks across currencies without a price cap",
            )?;
            seen.get(&key)
        } else {
            None
        };
        let count = observed.and_then(|r| r["matches"].as_u64());
        if let Some(url) = &links.faster_url {
            if count == Some(0) {
                add(
                    url,
                    "faster",
                    Stage::Skipped,
                    "No matches in the wider boot search",
                )?;
            } else {
                add(url, "faster", Stage::Ready, "Check faster boots")?;
            }
        }
        for (role, url, reason) in [
            (
                "compromise",
                &links.compromise_url,
                "Check a cheaper compromise",
            ),
            (
                "budget",
                &links.budget_url,
                "Check the separate spending ceiling",
            ),
            (
                "saved",
                &links.saved_url,
                "Review supplied filters after discovery",
            ),
        ] {
            if let Some(url) = url
                && Some(url) != links.discovery_url.as_ref()
            {
                add(url, role, Stage::Deferred, reason)?;
            }
        }
        let mut promoted = BTreeSet::new();
        let limit = if count.is_some_and(|n| n >= 50) { 2 } else { 1 };
        for (name, v) in &links.variants {
            if Some(&v.url) == links.faster_url.as_ref() {
                continue;
            }
            let key = trade::search_key(&v.url, &plan.league)?;
            let (stage, reason) = if observed.is_none() {
                (Stage::Deferred, "Review discovery first")
            } else if count.is_some_and(|n| n <= 10) {
                (
                    Stage::Skipped,
                    "Reviewed discovery covers these narrower filters",
                )
            } else if !seen.contains_key(&key)
                && (promoted.contains(&key) || promoted.len() < limit)
            {
                promoted.insert(key);
                (Stage::Ready, "Compare one optional roll with discovery")
            } else {
                (Stage::Deferred, "Try another optional roll if needed")
            };
            add(&v.url, name, stage, reason)?;
        }
    }
    let generated = jobs.iter().map(|j| j.targets.len()).sum::<usize>();
    let distinct = jobs.len();
    let mut out = json!({"league":plan.league,"mode":"Instant Buyout","ttl_seconds":RECHECK_TTL,
        "ready":[],"skipped":[],"cached":[],"deferred":[],"recheck":rechecks(plan,finals)?,
        "counts":{"generated":generated,"distinct":distinct,"duplicates":generated-distinct}});
    for mut job in jobs {
        let key = if let Some(val) = seen.get(&job.key) {
            job.observation = Some(val.clone());
            job.reason = "Recent review in this plan. Recheck finalists live.";
            "cached"
        } else {
            match job.stage {
                Stage::Ready => "ready",
                Stage::Deferred => "deferred",
                Stage::Skipped => "skipped",
            }
        };
        out[key].as_array_mut().unwrap().push(json!(job));
    }
    for k in ["ready", "skipped", "cached", "deferred", "recheck"] {
        out["counts"][k] = json!(out[k].as_array().unwrap().len());
    }
    Ok(out)
}

pub fn observe(
    plan: &mut Plan,
    searches: &Searches,
    url: &str,
    matches: u32,
    observed: i64,
    at: i64,
) -> Result<()> {
    ensure!(
        (0..RECHECK_TTL).contains(&at.saturating_sub(observed)),
        "Use a reviewed count from the last five minutes"
    );
    let key = trade::search_key(url, &plan.league)?;
    let mut linked = vec![];
    for (i, e) in plan.listings.iter().enumerate() {
        if e.trade_url
            .as_deref()
            .is_some_and(|u| trade::search_key(u, &plan.league).ok().as_ref() == Some(&key))
        {
            linked.push(i);
        }
    }
    let planned = searches.all().any(|(_, _, s)| {
        s.links
            .all()
            .any(|(_, u)| trade::search_key(u, &plan.league).ok().as_ref() == Some(&key))
    });
    ensure!(
        planned || !linked.is_empty(),
        "Choose an exact Instant Buyout result from this plan"
    );
    if let Some(row) = plan.market_checks.get(&key) {
        ensure!(
            storage::parse_time(&row.observed_at)? <= observed,
            "A newer count exists"
        )
    }
    let stamp = storage::timestamp(observed);
    if matches == 0 {
        for i in linked {
            let e = &mut plan.listings[i];
            if e.observed().is_none_or(|t| t <= observed) {
                e.empty_result_at = Some(stamp.clone());
            }
        }
    }
    plan.market_checks.retain(|_, r| r.fresh(at));
    plan.market_checks.insert(
        key,
        Check {
            matches,
            observed_at: stamp,
        },
    );
    plan.requires_buyout_url = true;
    Ok(())
}
