//! Public market data has a separate transport, cache and clock from sign-in.
pub mod browse;
pub mod cache;
pub mod exchange;
mod http;
pub mod scout;
pub mod unique;
use anyhow::{Context, Result, ensure};
use serde_json::Value;

pub(crate) fn read(path: &std::path::Path) -> Result<Value> {
    let bytes = crate::pack::read_bounded(path, 64 << 20)?;
    crate::trade::strict_json(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
        .context("Invalid market snapshot")
}
pub(crate) fn label(v: &Value) -> Result<&str> {
    let s = v.as_str().context("Missing market label")?;
    ensure!(
        !s.is_empty() && s.len() <= 250 && s.trim() == s && !s.chars().any(char::is_control),
        "Invalid market label"
    );
    Ok(s)
}
fn same_league(data: &Value, league: &str) -> Result<()> {
    ensure!(
        data.is_object() && data.get("league").is_none_or(|v| v == league),
        "Price belongs to another league"
    );
    Ok(())
}
fn rows<'a>(data: &'a Value, key: &str) -> Result<&'a [Value]> {
    let rows = data[key]
        .as_array()
        .context("Expected a list of market records")?;
    ensure!(
        !rows.is_empty() && rows.len() <= 100_000,
        "Missing or oversized market records"
    );
    Ok(rows)
}
fn amount(v: &Value) -> Result<f64> {
    let n = v
        .as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .context("Invalid market amount")?;
    crate::price::positive(n)
}
#[cfg(test)]
mod tests;
