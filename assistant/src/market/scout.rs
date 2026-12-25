//! Explicit Scout rates are a coherent, three-orb reporting snapshot.
//! Reading a different reporting unit never changes the saved observation.
use super::{
    amount,
    exchange::{self, Instrument, ORBS},
    http::{self, Feed, SCOUT, Transport},
    label,
};
use crate::{
    price::{self, BALLPARK, REVIEW_TTL},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub type Reference = BTreeMap<String, f64>;
fn validate(reference: &Reference) -> Result<()> {
    ensure!(reference.len() == 3, "Missing reference currency");
    for (_, code, _) in ORBS {
        let v = price::positive(*reference.get(code).context("Missing reference currency")?)?;
        for other in reference.values() {
            price::positive(v / other)?;
        }
    }
    Ok(())
}
pub fn parse(data: &Value) -> Result<Reference> {
    let mut result = Reference::new();
    for row in data.as_array().context("Expected reference currencies")? {
        let id = label(&row["BaseItemTypeId"])?;
        if let Some((_, code, _)) = ORBS.iter().find(|r| r.0 == id) {
            ensure!(
                row["RelativePrice"].is_number()
                    && result
                        .insert((*code).into(), amount(&row["RelativePrice"])?)
                        .is_none(),
                "Expected one numeric price per orb"
            );
        }
    }
    validate(&result)?;
    Ok(result)
}
pub fn save(db: &Connection, league: &str, reference: &Reference, at: i64) -> Result<()> {
    http::valid_league(league)?;
    validate(reference)?;
    let count = db.execute(
        "INSERT INTO reference_prices VALUES(?,?,?) ON CONFLICT(league) DO UPDATE SET
        observed=excluded.observed,prices=excluded.prices WHERE observed<=excluded.observed",
        params![league, at, serde_json::to_string(reference)?],
    )?;
    ensure!(count == 1, "Newer reference rates already saved");
    let list = ORBS.map(|(_, code, name)| {
        let mut row = Instrument::unpriced(code, name, SCOUT);
        row.observe(SCOUT, if code == "ex" { "unit" } else { "estimate" }, at);
        row.ex_value = Some(reference[code] / reference["ex"]);
        row.route = format!("{code} → Ex");
        row
    });
    exchange::replace(db, league, SCOUT, &list)?;
    storage::touch(db, league, at)?;
    Ok(())
}
fn read(db: &Connection, league: &str, at: i64) -> Result<Option<(i64, Reference)>> {
    let Some((stamp, raw)) = db
        .query_row(
            "SELECT observed,prices FROM reference_prices WHERE league=?",
            [league],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    ensure!((0..=at).contains(&stamp), "Invalid cached reference date");
    let data = serde_json::from_str(&raw)?;
    validate(&data)?;
    Ok(Some((stamp, data)))
}
#[derive(Clone, Debug, Serialize)]
pub struct Rates {
    pub league: String,
    pub source: String,
    pub unit: String,
    pub status: String,
    pub rates: Reference,
    pub rates_at: String,
    pub rates_stale: bool,
    pub warnings: Vec<String>,
    pub scope: String,
}
pub(crate) fn update(
    db: &mut Connection,
    api: Option<&dyn Transport>,
    league: &str,
    unit: &str,
    at: i64,
) -> Result<Rates> {
    http::valid_league(league)?;
    ensure!(ORBS.iter().any(|r| r.1 == unit), "Use ex, chaos or div");
    let mut cached = read(db, league, at)?;
    let mut warnings = vec![];
    let mut status = if api.is_none() { "offline" } else { "cached" };
    if let Some(api) = api
        && cached.as_ref().is_none_or(|(t, _)| at - *t >= REVIEW_TTL)
    {
        let attempt = (|| -> Result<_> {
            let response = http::fetch(db, api, Feed::Scout, league, at, None)?;
            let prices = parse(&response.body.context("Missing Scout reference data")?)?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            save(&tx, league, &prices, response.at)?;
            tx.commit()?;
            Ok((response.at, prices))
        })();
        match attempt {
            Ok(values) => {
                cached = Some(values);
                status = "refreshed"
            }
            Err(e) if cached.is_some() => {
                warnings.push(format!(
                    "Rate refresh failed. {e}. Using previous observation."
                ));
                status = "fallback"
            }
            Err(e) => bail!("Rate refresh failed. {e}. No valid cache for this league."),
        }
    }
    summarize(league, unit, at, cached, status, warnings)
}
pub(crate) fn offline(db: &Connection, league: &str, unit: &str, at: i64) -> Result<Rates> {
    http::valid_league(league)?;
    ensure!(
        ORBS.iter().any(|r| r.1 == unit),
        "Use ex, chaos or div for cached rates"
    );
    summarize(league, unit, at, read(db, league, at)?, "offline", vec![])
}
fn summarize(
    league: &str,
    unit: &str,
    at: i64,
    cached: Option<(i64, Reference)>,
    status: &str,
    mut warnings: Vec<String>,
) -> Result<Rates> {
    let (observed, prices) = cached.context("No reference rates saved for this league")?;
    let rates_stale = at - observed >= BALLPARK;
    if rates_stale {
        warnings.push("Reference rates are at least 24 hours old.".into());
    }
    let rates = prices
        .iter()
        .filter(|(k, _)| *k != unit)
        .map(|(k, v)| (k.clone(), v / prices[unit]))
        .collect();
    Ok(Rates {
        league: league.into(),
        source: SCOUT.into(),
        unit: unit.into(),
        rates,
        rates_at: storage::timestamp(observed),
        rates_stale,
        status: status.into(),
        warnings,
        scope: "Currency estimates only. Recheck gear prices and availability separately.".into(),
    })
}
pub fn refresh(home: &Path, league: &str, unit: &str, offline: bool, at: i64) -> Result<Rates> {
    let mut db = storage::open(home, !offline)?;
    if offline {
        update(&mut db, None, league, unit, at)
    } else {
        update(&mut db, Some(&http::Public::new(home)?), league, unit, at)
    }
}
