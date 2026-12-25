//! Prices are exact decimal totals in the original currencies. Only display
//! and score calculations convert an amount to a floating-point number.
use crate::item;
use anyhow::{Context, Result, ensure};
use rust_decimal::Decimal;
use std::collections::BTreeMap;
pub type Amounts = BTreeMap<String, Decimal>;

pub fn parse(n: &str) -> Result<Decimal> {
    let n = Decimal::from_str_exact(n.trim())
        .or_else(|_| Decimal::from_scientific(n.trim()))
        .context("Use a decimal amount")?;
    check(n)?;
    Ok(n.normalize())
}
pub fn check(amount: Decimal) -> Result<()> {
    ensure!(
        amount >= Decimal::ZERO && amount <= Decimal::from(1_000_000_000_000i64),
        "Expected a non-negative amount up to one trillion"
    );
    Ok(())
}
pub fn quoted(tokens: &[String]) -> Result<Amounts> {
    let mut map = Amounts::new();
    for token in tokens {
        let (key, n) = token.split_once('=').context("Supply CODE=AMOUNT")?;
        ensure!(
            map.insert(item::currency(key)?, parse(n)?).is_none(),
            "Multiple amounts for the same currency"
        );
    }
    Ok(map)
}
pub fn validate(map: &Amounts, positive: bool) -> Result<()> {
    ensure!(!positive || !map.is_empty(), "Supply a confirmed price");
    for (key, n) in map {
        ensure!(item::currency(key)? == *key, "Use canonical currency codes");
        check(*n)?;
        ensure!(
            !positive || *n > Decimal::ZERO,
            "All payment amounts must be positive"
        );
    }
    Ok(())
}
pub fn add(total: &mut Amounts, delta: &Amounts) -> Result<()> {
    for (code, amount) in delta {
        let v = total.entry(code.clone()).or_default();
        *v = v
            .checked_add(*amount)
            .context("Combined amount too large")?;
    }
    Ok(())
}
pub fn number(amount: Decimal) -> f64 {
    use rust_decimal::prelude::ToPrimitive;
    amount.to_f64().expect("finite decimal")
}
