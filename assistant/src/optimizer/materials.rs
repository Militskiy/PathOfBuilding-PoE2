use super::Options;
use crate::{
    money::{self, Amounts},
    plans::{
        Plan,
        budget::{Budget, Cost, Reject, Source},
    },
    runes::Book,
    stash::{self, Balances},
};
use anyhow::{Result, ensure};
use rusqlite::Connection;
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default)]
pub struct Sockets {
    pub rune_slots: Vec<String>,
    pub runes: Vec<String>,
    pub add_sockets: bool,
    pub replace_runes: bool,
    pub stock: Balances,
    pub keep_stock: Balances,
    pub material_price: Amounts,
    pub protect: BTreeSet<String>,
    pub protect_effect: BTreeSet<String>,
    pub no_speed_loss: bool,
    pub minimum: crate::item::Stats,
    pub buffer: crate::item::Stats,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Resources {
    pub owned: Balances,
    pub purchases: Balances,
    pub unknown_costs: Balances,
    pub material_cost: Decimal,
}
pub struct Supply {
    pub budget: Budget,
    pub stock: Balances,
    pub prices: Amounts,
    pub choices: Vec<String>,
    pub info: Value,
    pub warnings: Vec<String>,
}
pub struct Order {
    pub cost: Cost,
    pub resources: Resources,
}
#[derive(Debug)]
pub struct Failure {
    pub reject: Reject,
    pub missing: Balances,
}
impl Failure {
    fn invalid(reason: &'static str) -> Self {
        Self {
            reject: Reject {
                reason,
                short: Amounts::new(),
                cost: None,
                short_by: None,
            },
            missing: Balances::new(),
        }
    }
}
impl Supply {
    pub fn read(
        db: &Connection,
        plan: &Plan,
        book: &Book,
        opt: &Options,
        level: u32,
        at: i64,
    ) -> Result<Self> {
        let terms = &plan.budget;
        let Some(cfg) = &opt.sockets else {
            return Ok(Self {
                budget: terms.resolve_with(db, &plan.league, at, opt.use_cached_rates)?,
                stock: Balances::new(),
                prices: Amounts::new(),
                choices: vec![],
                info: Value::Null,
                warnings: vec![],
            });
        };
        let wallet = stash::wallet(db, &plan.league, None, false)?;
        let mut counts = wallet.balances;
        counts.extend(cfg.stock.clone());
        let valid = |k: &str| book.by_code.contains_key(k) || k == "artificer";
        money::validate(&cfg.material_price, false)?;
        ensure!(
            cfg.stock
                .keys()
                .chain(cfg.keep_stock.keys())
                .chain(cfg.material_price.keys())
                .all(|k| valid(k))
                && cfg.material_price.values().all(|n| *n > Decimal::ZERO),
            "Use supported rune or artificer stock and positive material prices"
        );
        let mut reserved = cfg.keep_stock.clone();
        for (code, amount) in &terms.reserve {
            if valid(code) {
                let n = reserved.entry(code.clone()).or_default();
                *n = (*n).max(amount.ceil().to_u64().unwrap_or(u64::MAX));
            }
        }
        // If a stack is also a means of payment, use a single binding ceiling.
        // A stock observation replaces tracked counts. A supplied budget remains a cap.
        let (mut terms, unconfirmed) = terms.select(&counts)?;
        let Source::Fixed(balances) = &mut terms.balances else {
            anyhow::bail!("Expected selected balances")
        };
        for (code, n) in &cfg.stock {
            if let Some(amount) = balances.get_mut(code) {
                *amount = (*amount).min(Decimal::from(*n));
            }
        }
        for (code, n) in &reserved {
            if balances.contains_key(code) {
                let value = terms.reserve.entry(code.clone()).or_default();
                *value = (*value).max(Decimal::from(*n));
            }
        }
        let budget =
            terms.resolve_selected(db, &plan.league, at, unconfirmed, opt.use_cached_rates)?;
        let mut stock = Balances::new();
        for (code, count) in counts {
            if !valid(&code) {
                continue;
            }
            let mut n = count.saturating_sub(reserved.get(&code).copied().unwrap_or(0));
            if let Some(left) = budget.left.get(&code) {
                n = n.min(left.floor().to_u64().unwrap_or_default());
            }
            stock.insert(code, n);
        }
        let requested = if cfg.runes.is_empty() {
            book.by_code
                .keys()
                .filter(|k| {
                    stock.get(*k).is_some_and(|n| *n > 0) || cfg.material_price.contains_key(*k)
                })
                .cloned()
                .collect()
        } else {
            cfg.runes
                .iter()
                .map(|n| crate::item::currency(n))
                .collect::<Result<BTreeSet<String>>>()?
        };
        let mut choices = vec![];
        let mut warnings = vec![];
        for code in requested {
            if let Some(r) = book.by_code.get(&code) {
                if r.level <= level {
                    choices.push(r.code.clone());
                } else {
                    warnings.push(format!("{} requires level {}", r.name, r.level));
                }
            } else {
                warnings.push(format!("Unsupported rune {code}"));
            }
        }
        let observed = wallet
            .records
            .iter()
            .filter(|r| stock.contains_key(&r.code) && !cfg.stock.contains_key(&r.code))
            .collect::<Vec<_>>();
        let info = json!({"available":stock,"reserved":reserved,"unit_prices":cfg.material_price,"supplied":cfg.stock,"observed":observed});
        Ok(Self {
            budget,
            stock,
            prices: cfg.material_price.clone(),
            choices,
            info,
            warnings,
        })
    }
    pub fn order(&self, used: &Balances, mut basket: Amounts) -> Result<Order, Failure> {
        let mut resources = Resources::default();
        for (key, n) in used {
            let available = self.stock.get(key).copied().unwrap_or_default().min(*n);
            if available > 0 {
                resources.owned.insert(key.clone(), available);
            }
            let remaining = *n - available;
            if remaining > 0 {
                resources.purchases.insert(key.clone(), remaining);
                if let Some(price) = self.prices.get(key) {
                    let cost = price
                        .checked_mul(Decimal::from(remaining))
                        .ok_or_else(|| Failure::invalid("material cost too large"))?;
                    resources.material_cost = resources
                        .material_cost
                        .checked_add(cost)
                        .ok_or_else(|| Failure::invalid("material cost too large"))?;
                } else {
                    resources.unknown_costs.insert(key.clone(), remaining);
                }
            }
        }
        if !resources.unknown_costs.is_empty() {
            let mut failure = Failure::invalid("missing material price");
            failure.missing = resources.unknown_costs;
            return Err(failure);
        }
        if resources.material_cost > Decimal::ZERO {
            let n = basket.entry(self.budget.unit.clone()).or_default();
            *n = n
                .checked_add(resources.material_cost)
                .ok_or_else(|| Failure::invalid("basket too large"))?;
        }
        let mut adjusted = None;
        if resources
            .owned
            .keys()
            .any(|k| self.budget.left.contains_key(k))
        {
            adjusted = Some(
                self.budget
                    .after_materials(&resources.owned)
                    .map_err(|_| Failure::invalid("reserved material"))?,
            );
        }
        let budget = adjusted.as_ref().unwrap_or(&self.budget);
        let cost = budget.check(&basket).map_err(|reject| Failure {
            reject,
            missing: Balances::new(),
        })?;
        Ok(Order { resources, cost })
    }
}
