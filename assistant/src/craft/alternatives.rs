//! Evaluate affordable replacements beside the unmodified candidate.
//! Keep stale, missing-price and failed rows visible and out of spending advice.
use super::{terms::Costs, trials::Outcome};
use crate::{
    build::Layout,
    gear::{ResultRow, Scenario},
    item::Item,
    optimizer::{
        inventory::{self, Candidate},
        merit::Merit,
    },
    profiles::Profile,
    snapshots::Snapshot,
};
use anyhow::{Result, ensure};
use rusqlite::Connection;
use rust_decimal::Decimal;
use serde_json::{Value, json};

/// Prices in the plan unit rank replacements. A second quote in the
/// attempt unit is required to justify choosing one over the craft.
struct Choice {
    id: String,
    score: f64,
    cost: Decimal,
    fresh: bool,
    amount: Option<Decimal>,
    detail: Value,
}
impl Choice {
    fn rank(&self) -> Merit<'_, str> {
        Merit {
            key: &self.id,
            score: self.score,
            cost: self.cost,
        }
    }
    fn summary(options: &[Self]) -> Value {
        let best = options.iter().min_by(|a, b| a.rank().overall(&b.rank()));
        let value = options.iter().min_by(|a, b| a.rank().value(&b.rank()));
        let cheap = options.iter().min_by(|a, b| a.rank().cheapest(&b.rank()));
        json!({"best_overall":best.map(|v|&v.detail),"best_value":value.map(|v|&v.detail),
            "cheapest":cheap.map(|v|&v.detail)})
    }
}
#[derive(Default)]
struct Group {
    attempted: usize,
    errors: Vec<Value>,
    options: Vec<Choice>,
}
impl Group {
    fn coverage(&self) -> Value {
        json!({"complete":self.errors.is_empty(),"attempted":self.attempted,"failed":self.errors.len(),
        "qualifying":self.options.len(),"verified_or_estimated":self.attempted-self.errors.len()})
    }
}
pub struct Alternatives {
    entries: Vec<Candidate>,
    pub evidence: Value,
    pub caution: Option<&'static str>,
    pub advice: Option<&'static str>,
    pub owned: Value,
    pub buy: Value,
    pub selected_price: Option<Decimal>,
}
impl Alternatives {
    pub fn gather(
        db: &Connection,
        s: &Snapshot,
        layout: &Layout,
        item: &Item,
        slot: Option<&str>,
        costs: &Costs,
        at: i64,
    ) -> Result<Self> {
        let mut out = Self {
            entries: vec![],
            evidence: json!({"excluded":{},"comparisons":[],"complete":false,"shortfalls":[],"unpriced":[],
                "balance_source":costs.budget.resolved.balance_source.as_deref().unwrap_or("supplied"),
                "spendable":costs.budget.left,"unit":costs.budget.unit,"cap":costs.budget.limit,
                "rates_at":costs.budget.resolved.rates_at,"rates_stale":costs.budget.stale}),
            caution: None,
            advice: None,
            owned: Value::Null,
            buy: Value::Null,
            selected_price: costs.replacement,
        };
        if let Some(price) = costs.replacement {
            out.buy = json!({"source":"supplied replacement","cost":price,"unit":costs.unit,"availability_verified":false});
            if costs.attempt >= Some(price) {
                out.advice = Some(
                    "The supplied replacement costs at most one attempt. Check its rolls and availability first.",
                )
            }
        }
        let Some(slot) = slot else { return Ok(out) };
        let rows = if let Some(plan) = &costs.plan {
            let mut selected = plan.clone();
            selected.slots = vec![slot.into()];
            selected
                .listings
                .retain(|e| e.slots.iter().any(|k| k == slot));
            let all = inventory::collect(db, s, layout, &selected, &costs.budget, at)?;
            out.evidence["excluded"] = json!(all.unavailable);
            for key in [
                "unpriced",
                "stale_listings",
                "undated_listings",
                "future_options",
                "missing_level_text",
                "asking_prices",
                "observed_at",
                "listings",
            ] {
                out.evidence[key] = all.info[key].clone();
            }
            if !all.unpriced.is_empty() {
                out.caution = Some("Confirm missing replacement prices before spending.")
            }
            all.entries
        } else {
            inventory::owned(db, s, layout, &[slot.into()], at)?.0
        };
        for e in rows {
            if e.key == item.id() {
                continue;
            }
            if let Err(reason) = costs.budget.check(&e.price) {
                out.evidence["excluded"][&e.id] = json!(reason);
                out.evidence["shortfalls"].as_array_mut().unwrap().push(json!({"id":e.id,"price":e.price,"reason":reason.reason,"short_by":reason.short_by,"missing":reason.short}));
                if reason.cost.is_none() {
                    out.caution = Some("Check missing exchange rates before comparing costs.")
                }
                continue;
            }
            out.entries.push(e)
        }
        Ok(out)
    }
    pub fn add(&self, cases: &mut Vec<Scenario>, slot: &str) {
        cases.extend(
            self.entries
                .iter()
                .map(|e| Scenario::single(&e.id, slot, &e.item.raw)),
        )
    }
    pub fn compare(
        &mut self,
        costs: &Costs,
        profile: &Profile,
        rows: &[ResultRow],
        control: Option<&Outcome>,
        at: i64,
    ) -> Result<()> {
        ensure!(
            rows.len() == self.entries.len(),
            "Incomplete replacement batch"
        );
        let mut owned = Group::default();
        let mut buy = Group::default();
        let mut checks = vec![];
        let baseline = control.map_or(0., |v| v.fit.score);
        for (e, row) in self.entries.iter().zip(rows) {
            let group = if e.owned() { &mut owned } else { &mut buy };
            group.attempted += 1;
            let cost = costs.budget.check(&e.price)?;
            let ask = costs
                .plan
                .as_ref()
                .and_then(|p| p.listings.iter().find(|r| r.id == e.id));
            let stale = ask.is_some_and(|a| a.stale(at));
            let undated = ask.is_some_and(|a| a.observed().is_none());
            let amount = if e.owned() {
                Some(Decimal::ZERO)
            } else if let Some(price) = e.price.get(&costs.unit) {
                Some(*price)
            } else {
                costs
                    .budget
                    .rates
                    .get(&costs.unit)
                    .and_then(|rate| cost.cost.checked_div(*rate))
            };
            let rate = !e.owned()
                && costs.budget.stale
                && (!e.price.contains_key(&costs.unit)
                    || !cost.exchange_needed.is_empty()
                    || costs.budget.limit.is_some() && !e.price.contains_key(&costs.budget.unit));
            let fresh = !stale && !undated && !rate && amount.is_some();
            let mut detail = json!({"id":e.id,"listing_id":e.id,"name":e.item.name,"cost":amount,"unit":costs.unit,
                "plan_cost":cost.cost,"plan_unit":costs.budget.unit,"verified":row.after.is_some()&&row.usable(),
                "price":e.price,"owned":e.owned(),"stale":stale,"rates_stale":rate,"time_unknown":undated,
                "observed_at":ask.and_then(|a|a.observed_at.as_ref()),"availability_verified":false,
                "trade_url":ask.and_then(|a|a.trade_url.as_ref()),"exchange_needed":cost.exchange_needed});
            let result = match Outcome::evaluate(profile, row, None, None) {
                Ok(result) => result,
                Err(err) => {
                    detail["reason"] = json!(err.to_string());
                    checks.push(detail);
                    group
                        .errors
                        .push(json!({"id":e.id,"reason":err.to_string()}));
                    self.caution =
                        Some("A replacement could not be verified. Check it before spending.");
                    continue;
                }
            };
            let score = result.fit.score;
            detail["fit"] = json!(result.fit);
            detail["delta"] = json!(result.delta);
            detail["losses"] = json!(result.losses);
            let qualifies = result.fit.improvement();
            detail["qualifies"] = json!(qualifies);
            if qualifies {
                group.options.push(Choice {
                    id: e.id.clone(),
                    score,
                    cost: cost.cost,
                    fresh,
                    amount,
                    detail: detail.clone(),
                });
            } else {
                self.evidence["excluded"][&e.id] = json!({"reason":"No positive gain meeting all known minimums",
                   "score":score,"deficits":result.fit.deficits,"unknown":result.fit.unknown_minimums});
            }
            checks.push(detail);
        }
        let eligible = |r: &Choice| r.fresh && r.score >= baseline && costs.attempt >= r.amount;
        if let Some(winner) = owned
            .options
            .iter()
            .min_by(|a, b| a.rank().overall(&b.rank()))
        {
            self.owned = winner.detail.clone();
            if eligible(winner) {
                self.advice =
                    Some("Check the owned alternative first. It costs no additional currency.");
            }
        }
        // A stronger, more expensive option cannot hide a comparable
        // alternative costing no more than one attempt.
        if let Some(winner) = buy.options.iter().min_by(|a, b| {
            (eligible(b), b.fresh)
                .cmp(&(eligible(a), a.fresh))
                .then_with(|| a.rank().overall(&b.rank()))
        }) {
            self.buy = winner.detail.clone();
            if winner.fresh {
                self.selected_price = winner.amount;
            }
            if eligible(winner) {
                self.advice=self.advice.or(Some("Check the comparable replacement first. Confirm the price, rolls and live availability."));
            } else if !winner.fresh {
                self.caution =
                    Some("Recheck replacement time, price and exchange rate before spending.");
            }
        }
        self.evidence["owned_coverage"] = owned.coverage();
        self.evidence["buy_coverage"] = buy.coverage();
        self.evidence["owned_recommendations"] = Choice::summary(&owned.options);
        self.evidence["recommendations"] = Choice::summary(&buy.options);
        self.evidence["complete"] = json!(owned.errors.is_empty() && buy.errors.is_empty());
        self.evidence["owned_errors"] = json!(owned.errors);
        self.evidence["buy_errors"] = json!(buy.errors);
        self.evidence["comparisons"] = Value::Array(checks);
        Ok(())
    }
    pub fn view(&self, gear: Option<&String>, control: &Value, craft: &[Value]) -> Value {
        json!({"keep":{"name":gear.and_then(|r|Item::parse(r).ok()).map(|i|i.name),"cost":Decimal::ZERO},
            "candidate":control,"craft":craft,"owned":self.owned,"buy":self.buy})
    }
}
