//! Actual material counts and comparison prices have separate meanings.
//! A price in Chaos never substitutes for a missing orb in the stash.
use super::{Method, Options};
use crate::{
    item::{self, Item},
    money,
    plans::{
        self, Plan,
        budget::{Budget, Terms},
    },
    snapshots::Snapshot,
    stash,
};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
pub struct Costs {
    pub unit: String,
    pub native: String,
    pub attempt: Option<Decimal>,
    pub replacement: Option<Decimal>,
    pub supply: Value,
    pub budget_unit: String,
    pub priced: Option<Decimal>,
    pub problem: Option<String>,
    pub enough: bool,
    #[serde(skip)]
    pub plan: Option<Plan>,
    #[serde(skip)]
    pub budget: Budget,
}
fn price(input: Option<&str>) -> Result<Option<Decimal>> {
    let n = input.map(money::parse).transpose()?;
    ensure!(n != Some(Decimal::ZERO), "Use a positive comparison price");
    Ok(n)
}
fn supply(wallet: &stash::Wallet, terms: &mut Terms, code: &str, explicit: u64) -> (Value, bool) {
    let protected = terms.reserve.entry(code.into()).or_default();
    *protected = (*protected).max(Decimal::from(explicit));
    let balance = wallet.balances.get(code).copied();
    let left = balance.map(|n| (Decimal::from(n) - *protected).max(Decimal::ZERO));
    let tabs = wallet
        .records
        .iter()
        .filter(|v| v.code == code)
        .collect::<Vec<_>>();
    (
        json!({"code":code,"balance":balance,"reserve":protected,"available":left,"observed":tabs}),
        left >= Some(Decimal::ONE),
    )
}
impl Costs {
    pub fn read(
        db: &Connection,
        s: &Snapshot,
        options: &Options,
        item: &Item,
        slot: Option<&str>,
        at: i64,
    ) -> Result<Self> {
        let method = options.method()?;
        let native = item::currency(method.material(item))?;
        let unit = options
            .unit
            .as_deref()
            .map(item::currency)
            .transpose()?
            .unwrap_or_else(|| native.clone());
        ensure!(
            native == unit || options.attempt.is_some(),
            "Specify --attempt in the same unit as --replacement"
        );
        let attempt = price(options.attempt.as_deref())?.unwrap_or(Decimal::ONE);
        let replacement = price(options.replacement.as_deref())?;
        let mut plan = if let Some(label) = &options.search {
            let original = plans::get(db, s, label)?;
            ensure!(
                slot.is_some_and(|v| original.slots.iter().any(|k| k == v)),
                "Select a slot covered by the saved plan"
            );
            let (mut plan, _) = original.exclude_paid(db, s, at)?;
            if let Some(id) = &options.offer {
                plan.listings.retain(|e| e.id == *id);
                ensure!(
                    plan.listings.len() == 1,
                    "No active unpaid offer with this ID"
                );
                let offer = &plan.listings[0];
                ensure!(
                    offer.issue(&s.league, plan.requires_link()).is_none(),
                    "Offer is missing a valid Instant Buyout search or has a conflicting status"
                );
                ensure!(
                    offer.slots.iter().any(|a| Some(a.as_str()) == slot),
                    "Offer does not cover this slot"
                );
            }
            Some(plan)
        } else {
            None
        };
        let wallet = stash::wallet(db, &s.league, None, false)?;
        let mut terms = plan
            .as_ref()
            .map(|p| p.budget.clone())
            .unwrap_or_else(|| Terms {
                unit: unit.clone(),
                ..Terms::default()
            });
        let (mut supply_view, mut enough) = supply(&wallet, &mut terms, &native, options.reserve);
        let total = if let Method::Omen(side) = method {
            let name = side.name();
            let code = item::currency(name)?;
            let (mut omen, ok) = supply(&wallet, &mut terms, &code, options.reserve_omen);
            enough &= ok;
            let cost = price(options.omen_cost.as_deref())?;
            omen["cost"] = json!(cost);
            omen["name"] = json!(name);
            supply_view["omen"] = omen;
            supply_view["orb_cost"] = json!(attempt);
            cost.map(|p| p.checked_add(attempt).context("Price overflow"))
                .transpose()?
        } else {
            Some(attempt)
        };
        let budget = terms.resolve(db, &s.league, at)?;
        if let Some(plan) = &mut plan {
            plan.budget = terms;
        }
        let mut problem = None;
        let priced = total.and_then(|total| {
            let basket = [(unit.clone(), total)].into();
            let n = budget.quote(&basket);
            if plan.is_some() {
                match budget.check(&basket) {
                    Err(err) => problem = Some(err.reason.to_owned()),
                    Ok(cost)
                        if budget.stale
                            && (!cost.exchange_needed.is_empty() || unit != budget.unit) =>
                    {
                        problem = Some("The attempt relies on a stale exchange rate.".into());
                    }
                    Ok(_) => {}
                }
            }
            n
        });
        supply_view["plan_error"] = json!(problem);
        Ok(Self {
            unit,
            native,
            attempt: total,
            replacement,
            supply: supply_view,
            budget_unit: budget.unit.clone(),
            priced,
            problem,
            enough,
            plan,
            budget,
        })
    }
}
