//! League, base, variant and corruption are part of the price identity.
//! A manually reported sale is history. Only estimates enter automatic valuation.
use super::{amount, exchange, label, rows, same_league};
use crate::{
    item,
    price::{self, Rate},
    storage, trade,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Unique {
    pub league: String,
    pub name: String,
    pub base: String,
    pub variant: String,
    pub corrupted: bool,
    pub source: String,
    pub kind: String,
    pub observed: i64,
    pub observed_at: String,
    pub unit: String,
    pub amount: Option<f64>,
    pub listing_count: Option<u32>,
    pub price_category: Option<String>,
    pub stale: bool,
    pub ex_value: Option<f64>,
    pub rate: Option<Rate>,
    pub availability_verified: bool,
}
impl Unique {
    fn convert(&mut self, db: &Connection, at: i64) -> Result<()> {
        self.stale = !(0..price::BALLPARK).contains(&(at - self.observed));
        if let Some(amount) = self.amount
            && !self.stale
            && self.listing_count != Some(0)
        {
            self.rate = price::rate(db, &self.league, &self.unit, at)?;
            self.ex_value = self
                .rate
                .as_ref()
                .map(|r| r.ex * amount)
                .filter(|n| n.is_finite() && *n > 0.);
        }
        Ok(())
    }
}
fn one(
    league: &str,
    context: &Value,
    v: &Value,
    ninja: bool,
    category: Option<&str>,
    at: i64,
) -> Result<Unique> {
    same_league(v, league)?;
    let inherited = |s: &str| v.get(s).unwrap_or(&context[s]);
    let source = if ninja {
        "poe.ninja"
    } else {
        label(inherited("source"))?
    };
    let unit = if let Some(core) = context.get("core").filter(|_| ninja) {
        let primary = exchange::code(label(&core["primary"])?);
        ensure!(
            matches!(primary.as_str(), "div" | "ex" | "chaos"),
            "Unknown overview currency"
        );
        primary
    } else {
        item::currency(label(inherited("unit"))?)?
    };
    let kind = if ninja {
        "estimate"
    } else {
        v.get("kind").map(label).transpose()?.unwrap_or("estimate")
    };
    ensure!(
        matches!(kind, "estimate" | "ask") || kind == "confirmed_sale" && v["confirmed"] == true,
        "Confirm a sale explicitly"
    );
    ensure!(
        !source.eq_ignore_ascii_case("poe.ninja") || kind == "estimate",
        "Provider values are estimates"
    );
    let observed = if category.is_some() {
        at
    } else {
        storage::parse_time(label(inherited("observed_at"))?)?
    };
    ensure!(observed <= at, "Observation in the future");
    let variant = match v.get("variant") {
        None | Some(Value::Null) if ninja => "default",
        Some(Value::String(s)) if s.is_empty() && ninja => "default",
        Some(value) => label(value)?,
        _ => anyhow::bail!("Supply a variant or default"),
    };
    let count = &v[if ninja {
        "listingCount"
    } else {
        "listing_count"
    }];
    let listing_count: Option<u32> = serde_json::from_value(count.clone())?;
    let corrupted = v
        .get("corrupted")
        .map(|c| c.as_bool().context("Expected a corruption flag"))
        .transpose()?
        .unwrap_or(false);
    Ok(Unique {
        league: league.into(),
        name: label(&v["name"])?.into(),
        base: label(&v[if ninja { "baseType" } else { "base" }])?.into(),
        corrupted,
        variant: variant.into(),
        unit,
        source: source.into(),
        kind: kind.into(),
        amount: if category.is_some()
            && (v["primaryValue"].is_null() || v["primaryValue"].as_f64() == Some(0.))
        {
            None
        } else {
            Some(amount(&v[if ninja { "primaryValue" } else { "value" }])?)
        },
        observed,
        observed_at: storage::timestamp(observed),
        listing_count,
        price_category: category.map(str::to_owned),
        stale: false,
        rate: None,
        ex_value: None,
        availability_verified: false,
    })
}
pub(crate) fn overview(league: &str, category: &str, data: &Value, at: i64) -> Result<Vec<Unique>> {
    same_league(data, league)?;
    same_league(&data["core"], league)?;
    let mut list = vec![];
    for v in rows(data, "lines")? {
        same_league(v, league)?;
        list.push(one(league, data, v, true, Some(category), at)?)
    }
    ensure!(
        list.iter()
            .any(|r| r.amount.is_some() && r.listing_count != Some(0)),
        "Category has no usable estimates"
    );
    Ok(list)
}
fn save(db: &Connection, row: &Unique) -> Result<usize> {
    let query = if row.price_category.is_some() {
        "INSERT INTO overview_prices(league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count,category) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
    } else {
        "INSERT INTO estimates(league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count)
            SELECT ?,?,?,?,?,?,?,?,?,?,? WHERE ? IS NULL ON CONFLICT DO NOTHING"
    };
    Ok(db.prepare_cached(query)?.execute(params![
        row.league,
        row.name,
        row.base,
        row.variant,
        row.corrupted,
        row.kind,
        row.source,
        row.observed,
        row.unit,
        row.amount,
        row.listing_count,
        row.price_category
    ])?)
}
pub fn import(db: &mut Connection, league: &str, data: &Value, at: i64) -> Result<usize> {
    trade::league(league)?;
    ensure!(
        data["league"] == league,
        "Expected the selected league in this snapshot"
    );
    let ninja = data.get("lines").is_some();
    ensure!(
        !ninja || data["source"] == "poe.ninja" && data.get("items").is_none(),
        "Expected a dated poe.ninja overview"
    );
    if let Some(core) = data.get("core") {
        same_league(core, league)?
    }
    let tx = db.transaction()?;
    let mut count = 0;
    for v in rows(data, if ninja { "lines" } else { "items" })? {
        count += save(&tx, &one(league, data, v, ninja, None, at)?)?;
    }
    storage::touch(&tx, league, at)?;
    tx.commit()?;
    Ok(count)
}
pub(crate) fn replace(
    db: &Connection,
    league: &str,
    category: &str,
    list: &[Unique],
) -> Result<()> {
    db.execute(
        "DELETE FROM overview_prices WHERE league=? AND category=?",
        params![league, category],
    )?;
    for row in list {
        save(db, row)?;
    }
    Ok(())
}
pub fn read(db: &Connection, league: &str, query: &str, at: i64) -> Result<Vec<Unique>> {
    let mut stmt=db.prepare("SELECT name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count,category
        FROM unique_rows WHERE league=?1 AND observed<=?2 AND (instr(lower(name),lower(?3)) OR instr(lower(base),lower(?3)))
        ORDER BY observed DESC,source,name,base,variant,unit,amount")?;
    let mut rows = stmt.query(params![trade::league(league)?, at, query])?;
    let mut result = vec![];
    while let Some(r) = rows.next()? {
        let stamp = r.get(6)?;
        let mut row = Unique {
            league: league.into(),
            name: r.get(0)?,
            base: r.get(1)?,
            variant: r.get(2)?,
            corrupted: r.get(3)?,
            kind: r.get(4)?,
            source: r.get(5)?,
            observed: stamp,
            observed_at: storage::timestamp(stamp),
            unit: r.get(7)?,
            amount: r.get(8)?,
            listing_count: r.get(9)?,
            price_category: r.get(10)?,
            stale: false,
            ex_value: None,
            rate: None,
            availability_verified: false,
        };
        row.convert(db, at)?;
        result.push(row)
    }
    Ok(result)
}
