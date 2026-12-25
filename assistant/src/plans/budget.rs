//! Resolve stash-based budgets at read time. Material consumption and the
//! entire basket share a single balance after protected quantities are held.
use crate::{
    item,
    market::scout,
    money::{self, Amounts},
    stash::{self, Balances},
    storage,
};
use anyhow::{Result, ensure};
use rusqlite::Connection;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Source {
    Fixed(Amounts),
    Named(String),
}
impl Default for Source {
    fn default() -> Self {
        Self::Named("stash".into())
    }
}
fn standard_unit() -> String {
    "ex".into()
}
fn legacy_convert() -> bool {
    true
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    #[serde(default = "standard_unit")]
    pub unit: String,
    #[serde(default)]
    pub balances: Source,
    #[serde(default)]
    pub reserve: Amounts,
    #[serde(default = "legacy_convert")]
    pub convert: bool,
    #[serde(default)]
    pub rates: Amounts,
    #[serde(default)]
    pub rates_at: Option<String>,
    #[serde(default)]
    pub cap: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_source: Option<String>,
}
impl Default for Terms {
    fn default() -> Self {
        Self {
            unit: "ex".into(),
            balances: Source::default(),
            reserve: Amounts::new(),
            convert: false,
            rates: Amounts::new(),
            rates_at: None,
            cap: None,
            balance_source: None,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Budget {
    pub unit: String,
    pub left: Amounts,
    pub rates: Amounts,
    pub stale: bool,
    pub total: Option<Decimal>,
    pub limit: Option<Decimal>,
    pub convert: bool,
    pub resolved: Terms,
    pub unconfirmed: Vec<String>,
    pub cached: Option<RateInfo>,
}
#[derive(Clone, Debug, Serialize)]
pub struct RateInfo {
    #[serde(flatten)]
    pub snapshot: scout::Rates,
    pub saved_rates_at: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Cost {
    pub cost: Decimal,
    pub prices: Amounts,
    pub exchange_needed: Amounts,
    pub remaining: Option<Decimal>,
    pub balances_after: Option<Amounts>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Reject {
    pub reason: &'static str,
    pub short: Amounts,
    pub cost: Option<Decimal>,
    pub short_by: Option<Decimal>,
}
impl std::fmt::Display for Reject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason)
    }
}
impl std::error::Error for Reject {}

impl Terms {
    pub fn resolve(&self, db: &Connection, league: &str, at: i64) -> Result<Budget> {
        self.resolve_with(db, league, at, false)
    }
    pub(crate) fn resolve_with(
        &self,
        db: &Connection,
        league: &str,
        at: i64,
        use_cached: bool,
    ) -> Result<Budget> {
        let counts = if matches!(self.balances, Source::Named(_)) {
            stash::wallet(db, league, None, false)?.balances
        } else {
            Balances::new()
        };
        let (terms, unconfirmed) = self.select(&counts)?;
        terms.resolve_selected(db, league, at, unconfirmed, use_cached)
    }
    /// Select funds before refreshing a quote. A change of reporting prices
    /// must never make extra currencies spendable without player consent.
    pub(crate) fn select(&self, counts: &Balances) -> Result<(Self, Vec<String>)> {
        let mut terms = self.clone();
        let mut unconfirmed = vec![];
        if let Source::Named(name) = &self.balances {
            ensure!(name == "stash", "Choose balances or stash");
            let mut selected = Amounts::new();
            for key in std::iter::once(&self.unit)
                .chain(self.rates.keys())
                .chain(self.reserve.keys())
                .collect::<BTreeSet<_>>()
            {
                if let Some(n) = counts.get(key) {
                    selected.insert(key.clone(), Decimal::from(*n));
                } else {
                    unconfirmed.push(key.clone());
                }
            }
            terms.balance_source = Some("stash".into());
            terms.balances = Source::Fixed(selected);
        }
        Ok((terms, unconfirmed))
    }
    pub(crate) fn resolve_selected(
        &self,
        db: &Connection,
        league: &str,
        at: i64,
        unconfirmed: Vec<String>,
        use_cached: bool,
    ) -> Result<Budget> {
        ensure!(
            item::currency(&self.unit)? == self.unit,
            "Choose a canonical reporting unit"
        );
        money::validate(&self.reserve, false)?;
        money::validate(&self.rates, false)?;
        ensure!(
            !self.rates.contains_key(&self.unit) && self.rates.values().all(|n| *n > Decimal::ZERO),
            "Supply positive rates only for other currencies"
        );
        if let Some(cap) = self.cap {
            money::check(cap)?;
        }
        let mut stamp = self
            .rates_at
            .as_deref()
            .map(storage::parse_time)
            .transpose()?;
        ensure!(
            self.rates.is_empty() || stamp.is_some(),
            "Include rates_at with conversion rates"
        );
        ensure!(
            stamp.is_none_or(|t| t <= at),
            "Rates cannot be observed in the future"
        );
        let mut resolved = self.clone();
        let cached = if use_cached {
            let snapshot = scout::offline(db, league, &self.unit, at)?;
            ensure!(
                self.rates.keys().all(|k| snapshot.rates.contains_key(k)),
                "Cannot mix custom rates with cached rates. Use the saved budget instead."
            );
            resolved.rates.clear();
            for (code, v) in &snapshot.rates {
                let amount = money::parse(&v.to_string())?;
                ensure!(amount > Decimal::ZERO, "Invalid cached rate");
                resolved.rates.insert(code.clone(), amount);
            }
            stamp = Some(storage::parse_time(&snapshot.rates_at)?);
            Some(RateInfo {
                snapshot,
                saved_rates_at: self.rates_at.clone(),
            })
        } else {
            None
        };
        resolved.rates_at = stamp.map(storage::timestamp);
        let Source::Fixed(mut left) = self.balances.clone() else {
            anyhow::bail!("Select funds before pricing")
        };
        money::validate(&left, false)?;
        for (code, v) in &self.reserve {
            ensure!(
                left.get(code).copied().unwrap_or_default() >= *v,
                "Reserve exceeds available {code}"
            );
            if let Some(n) = left.get_mut(code) {
                *n -= v;
            }
        }
        let mut rates = resolved.rates.clone();
        rates.insert(self.unit.clone(), Decimal::ONE);
        let mut budget = Budget {
            unit: self.unit.clone(),
            left,
            rates,
            stale: stamp.is_some_and(|t| at.saturating_sub(t) >= 86400),
            total: None,
            limit: self.cap,
            convert: self.convert,
            resolved,
            unconfirmed,
            cached,
        };
        budget.total = budget.quote(&budget.left);
        Ok(budget)
    }
}
impl Budget {
    pub fn missing(&self) -> Vec<String> {
        self.left
            .iter()
            .filter(|(k, n)| !n.is_zero() && !self.rates.contains_key(*k))
            .map(|(k, _)| k.clone())
            .collect()
    }
    pub fn ceiling(&self) -> Decimal {
        let native = self.left.get(&self.unit).copied().unwrap_or_default();
        let amount = if self.convert {
            self.total.unwrap_or(native)
        } else {
            native
        };
        self.limit.map_or(amount, |v| amount.min(v))
    }
    pub fn quote(&self, basket: &Amounts) -> Option<Decimal> {
        basket
            .iter()
            .filter(|(_, n)| !n.is_zero())
            .try_fold(Decimal::ZERO, |total, (code, n)| {
                total.checked_add(n.checked_mul(*self.rates.get(code)?)?)
            })
    }
    pub fn after_materials(&self, used: &Balances) -> Result<Self> {
        let mut reduced = self.clone();
        for (code, n) in used {
            if let Some(left) = reduced.left.get_mut(code) {
                let take = Decimal::from(*n);
                ensure!(*left >= take, "Not enough spendable {code} after reserves");
                *left -= take;
            }
        }
        reduced.total = reduced.quote(&reduced.left);
        Ok(reduced)
    }
    pub fn check(&self, basket: &Amounts) -> Result<Cost, Reject> {
        let cost = self.quote(basket);
        let short = basket
            .iter()
            .filter_map(|(k, n)| {
                let balance = self.left.get(k).copied().unwrap_or_default();
                if *n > balance {
                    Some((k.clone(), *n - balance))
                } else {
                    None
                }
            })
            .collect::<Amounts>();
        let fail = |reason, short_by| Reject {
            reason,
            short: short.clone(),
            cost,
            short_by,
        };
        if basket.values().any(|n| *n < Decimal::ZERO) {
            return Err(fail("invalid asking price", None));
        }
        if !short.is_empty() && !self.convert {
            return Err(fail("insufficient balance", None));
        }
        let cost = cost.ok_or_else(|| fail("missing conversion rate", None))?;
        if let Some(limit) = self.limit
            && cost > limit
        {
            return Err(fail("over cap", Some(cost - limit)));
        }
        if !short.is_empty() {
            let total = self
                .total
                .ok_or_else(|| fail("missing balance rate", None))?;
            if cost > total {
                return Err(fail("over budget", Some(cost - total)));
            }
        }
        let remaining = match (self.total, self.limit) {
            (Some(total), Some(limit)) => Some(total.min(limit) - cost),
            (v, None) | (None, v) => v.map(|n| n - cost),
        };
        let balances_after = short.is_empty().then(|| {
            let mut left = self.left.clone();
            for (k, v) in basket {
                if let Some(n) = left.get_mut(k) {
                    *n -= v;
                }
            }
            left
        });
        Ok(Cost {
            cost,
            prices: basket.clone(),
            exchange_needed: short,
            remaining,
            balances_after,
        })
    }
}
