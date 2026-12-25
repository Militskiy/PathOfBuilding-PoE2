//! Historical asks, estimates, completed trades and user quotes remain
//! distinct. Old credentials, executable paths and cache leases are ignored.
use super::{Report, label, number, record, scrub, stamp, string, touch};
use crate::{
    catalog, item,
    market::{
        self,
        exchange::{self, Instrument, Prices},
        scout,
    },
    price::{self, Observation, Rate},
    score, storage, trade,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, Row, params};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

fn text(r: &Row<'_>, i: usize) -> Result<String> {
    Ok(r.get(i)?)
}
fn rate(
    db: &Connection,
    l: &str,
    code: &str,
    ex: f64,
    at: i64,
    source: &str,
    route: &str,
) -> Result<()> {
    price::save_rate(
        db,
        l,
        &Rate {
            unit: item::currency(code)?,
            ex: price::positive(ex)?,
            observed: at,
            source: source.into(),
            route: route.into(),
        },
    )
}
fn rates(tx: &Connection, data: &Value, path: &Path) -> Result<()> {
    let l = trade::league(string(data, "league")?)?;
    ensure!(
        path.file_stem().and_then(|v| v.to_str()) == Some(&item::hash(l)),
        "Rate cache identity mismatch"
    );
    let values = data["reference"]
        .as_object()
        .context("Missing reference prices")?
        .iter()
        .map(|(code, v)| Ok((item::currency(code)?, number(v)?)))
        .collect::<Result<_>>()?;
    scout::save(tx, l, &values, stamp(&data["rates_at"])?)
}
fn samples(tx: &Connection, data: &Value, path: &Path) -> Result<()> {
    let l = trade::league(string(data, "league")?)?;
    ensure!(
        path.parent()
            .and_then(Path::file_name)
            .and_then(|p| p.to_str())
            == Some(&item::fingerprint(l)),
        "Price cache belongs to another league"
    );
    let file = path.file_name().unwrap().to_string_lossy();
    if file == "exchange.json" {
        let mut rows = vec![];
        for (code, v) in data["prices"]
            .as_object()
            .context("Missing saved exchange prices")?
        {
            let code = item::currency(code)?;
            let unit = item::currency(string(v, "unit")?)?;
            let at = stamp(&v["observed_at"])?;
            let n = price::positive(number(&v["each"])?)?;
            let mut row = Instrument::unpriced(&code, &code, exchange::SAVED);
            row.observe("poe.ninja", "estimate", at);
            row.unit = Some(unit.clone());
            row.amount = Some(n);
            row.route = format!("{code} to {unit}");
            row.ex_value = if unit == "ex" { Some(n) } else { None };
            touch(tx, l, at)?;
            rows.push(row);
        }
        exchange::replace(tx, l, exchange::SAVED, &rows)?;
    } else {
        let mut raw = data.clone();
        if raw["asks"].is_null() {
            raw["asks"] = json!([])
        }
        let observation: Observation = serde_json::from_value(raw)?;
        ensure!(
            file == format!(
                "{}{}.json",
                observation.key,
                if observation.broader { ".broader" } else { "" }
            ),
            "Mismatched price identity"
        );
        let result = price::record(tx, &observation, storage::now())?;
        touch(tx, l, result.observed)?;
    }
    Ok(())
}
pub(super) fn companions(
    root: &Path,
    files: &[PathBuf],
    tx: &Connection,
    report: &mut Report,
) -> Result<()> {
    for path in files {
        let value = market::read(&root.join(path))?;
        match path.to_str().context("Invalid companion name")? {
            "loot-rules.json" => {
                let edits: score::Edits = serde_json::from_value(value)?;
                score::apply(&edits)?;
                storage::save(tx, "loot-rules", &edits)?;
            }
            "desktop-skills.json" => {
                let mut skills: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> =
                    serde_json::from_value(value)?;
                for (l, names) in &mut skills {
                    for (n, choices) in names {
                        crate::snapshots::check_key(l, n)?;
                        choices.retain(|k, v| {
                            label(k).is_ok() && label(v).is_ok() && !super::restricted(k)
                        });
                    }
                }
                storage::save(tx, "desktop-skills", &skills)?;
            }
            "character-list.json" => {
                let stamp = value["stamp"]
                    .as_u64()
                    .context("Missing roster timestamp")?;
                let members = value["members"]
                    .as_array()
                    .context("Missing roster members")?;
                ensure!(members.len() <= 1024, "Oversized roster");
                for row in members {
                    let l = string(row, "league")?;
                    let n = string(row, "name")?;
                    crate::snapshots::check_key(l, n)?;
                    let level = row["level"]
                        .as_u64()
                        .filter(|v| (1..=100).contains(v))
                        .context("Invalid roster level")?;
                    let class = label(string(row, "class_name")?)?;
                    record(
                        tx,
                        "roster",
                        &json!([l, n]),
                        json!({"league":l,"name":n,"level":level,"class_name":class,"stamp":stamp}),
                    )?;
                    report.count("roster_members");
                }
            }
            _ if path.starts_with("rates") => rates(tx, &value, path)?,
            _ if path.starts_with("loot-prices") => samples(tx, &value, path)?,
            _ => bail!("Unexpected companion file"),
        }
    }
    Ok(())
}
fn uniques(db: &Connection, tx: &Connection, table: &str) -> Result<()> {
    let mut statement = db.prepare(&format!("SELECT * FROM {table}"))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (l, name, base) = (text(row, 0)?, text(row, 1)?, text(row, 2)?);
        let variant = row.get::<_, Option<String>>(3)?.unwrap_or_default();
        let corrupted: i64 = row.get(4)?;
        let (kind, source) = (text(row, 5)?, text(row, 6)?);
        let observed = storage::parse_time(&text(row, 7)?)?;
        let unit = item::currency(&text(row, 8)?)?;
        let amount = price::positive(text(row, 9)?.parse()?)?;
        let count = row.get::<_, Option<u32>>(10)?;
        touch(tx, &l, observed)?;
        if table == "unique_prices" {
            tx.execute(
                "INSERT INTO estimates VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    l, name, base, variant, corrupted, kind, source, observed, unit, amount, count
                ],
            )?;
        } else {
            let category = text(row, 11)?;
            tx.execute(
                "INSERT INTO overview_prices VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    l, category, name, base, variant, corrupted, kind, source, observed, unit,
                    amount, count
                ],
            )?;
        }
    }
    Ok(())
}
fn exchange_rows(db: &Connection, tx: &Connection, report: &Report) -> Result<()> {
    if report.contains("exchange_cache") {
        let mut q = db.prepare("SELECT league,payload FROM exchange_cache")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let l = text(r, 0)?;
            let value: Value = serde_json::from_str(&text(r, 1)?)?;
            record(tx, "exchange_cache", &json!(trade::league(&l)?), value)?;
        }
    }
    if report.contains("exchange_prices") {
        let mut q = db.prepare("SELECT league,code,observed,details FROM exchange_prices")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let l = text(r, 0)?;
            let code = item::currency(&text(r, 1)?)?;
            let at = storage::parse_time(&text(r, 2)?)?;
            let v: Value = serde_json::from_str(&text(r, 3)?)?;
            let category = if v["basis"] == "traded" {
                exchange::HISTORY
            } else {
                v["category"].as_str().unwrap_or("Legacy overview")
            };
            let mut row =
                Instrument::unpriced(&code, v["name"].as_str().unwrap_or(&code), category);
            let basis = v["basis"].as_str().unwrap_or("unknown");
            let provider = if category == exchange::HISTORY {
                "GGG"
            } else {
                "poe.ninja"
            };
            row.observe(provider, basis, at);
            row.item_id = v["item_id"].as_str().map(str::to_owned);
            row.api_id = v["api_id"].as_str().map(str::to_owned);
            row.volume = v["volume"].as_u64();
            row.via = v["via"].as_str().map(str::to_owned);
            row.route = format!("{code} to Ex");
            if let Some(n) = v.get("ex_value").filter(|v| !v.is_null()) {
                let ex = price::positive(number(n)?)?;
                row.ex_value = Some(ex);
                if code != "ex" {
                    rate(tx, &l, &code, ex, at, provider, &row.route)?
                }
            }
            touch(tx, &l, at)?;
            tx.execute(
                "INSERT INTO exchange_rows VALUES(?,?,?,?)",
                params![l, category, code, serde_json::to_string(&row)?],
            )?;
        }
    }
    if report.contains("exchange_quotes") {
        let mut q = db.prepare("SELECT league,code,buy,sell,observed FROM exchange_quotes")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let l = text(r, 0)?;
            let code = item::currency(&text(r, 1)?)?;
            let prices = Prices::parse(&text(r, 2)?, &text(r, 3)?)?;
            let at = storage::parse_time(&text(r, 4)?)?;
            touch(tx, &l, at)?;
            let name=tx.query_row("SELECT coalesce((SELECT json_extract(details,'$.name') FROM exchange_rows WHERE league=? AND code=? LIMIT 1),?)",
                params![l,code,code],|r|r.get::<_,String>(0))?;
            tx.execute(
                "INSERT INTO manual_quotes VALUES(?,?,?,?,?,?)",
                params![l, code, name, at, prices.buy, prices.sell],
            )?;
            rate(
                tx,
                &l,
                &code,
                prices.midpoint(),
                at,
                "manual",
                "Player midpoint",
            )?;
        }
    }
    Ok(())
}
pub(super) fn convert(db: &Connection, tx: &Connection, report: &mut Report) -> Result<()> {
    for table in ["unique_prices", "economy_unique"] {
        if report.contains(table) {
            uniques(db, tx, table)?
        }
    }
    exchange_rows(db, tx, report)?;
    if report.contains("market_snapshots") {
        let mut q = db.prepare("SELECT league,refreshed,categories FROM market_snapshots")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let l = text(r, 0)?;
            let at = storage::parse_time(&text(r, 1)?)?;
            let data: Value = serde_json::from_str(&text(r, 2)?)?;
            touch(tx, &l, at)?;
            tx.execute(
                "INSERT INTO market_attempts VALUES(?1,'legacy',?2,?2,?2,NULL,0)",
                params![l, at],
            )?;
            for (name, v) in data.as_object().context("Invalid market metadata")? {
                tx.execute("INSERT INTO market_feeds(league,category,provider,requested,checked,downloaded,count,unpriced)
                    VALUES(?1,?2,'poe.ninja',?3,?3,?3,?4,?5)",params![l,label(name)?,at,v["count"].as_i64().unwrap_or(0),v["unpriced"].as_i64().unwrap_or(0)])?;
                if let Some(rate_) = v.get("ex_per_div").filter(|v| !v.is_null()) {
                    rate(
                        tx,
                        &l,
                        "div",
                        number(rate_)?,
                        at,
                        &format!("overview · {name}"),
                        "Div to Ex",
                    )?;
                }
            }
        }
        report.warn("Imported cache dates are historical. The first explicit refresh enables future daily refreshes.");
    }
    if report.contains("market_attempts") {
        let mut q = db.prepare("SELECT league,started,finished,error FROM market_attempts")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let l = text(r, 0)?;
            let Some(t) = r.get::<_, Option<String>>(1)? else {
                continue;
            };
            let at = storage::parse_time(&t)?;
            let finish = r
                .get::<_, Option<String>>(2)?
                .as_deref()
                .map(storage::parse_time)
                .transpose()?;
            let error = if finish.is_none() {
                Some("Interrupted legacy refresh")
            } else if r.get::<_, Option<String>>(3)?.is_some() {
                Some("Legacy refresh failed")
            } else {
                None
            };
            tx.execute("INSERT INTO market_attempts VALUES(?1,'legacy',?2,?3,NULL,?4,0)
                ON CONFLICT(league) DO UPDATE SET started=excluded.started, finished=excluded.finished, failure=excluded.failure",
                params![trade::league(&l)?,at,finish.unwrap_or(at),error])?;
        }
    }
    Ok(())
}
pub(super) fn catalog(db: &Connection, home: &Path, report: &mut Report) -> Result<()> {
    if report.counts["catalog"] == 0 {
        return Ok(());
    }
    let mut out = Connection::open(catalog::path(home))?;
    out.execute_batch(include_str!("../catalog/schema.sql"))?;
    let tx = out.transaction()?;
    for (sql, insert) in [
        (
            "SELECT kind,key,name,data FROM catalog",
            "INSERT INTO records VALUES(?,?,?,?)",
        ),
        (
            "SELECT base,pool FROM base_pool",
            "INSERT INTO pools VALUES(?,?)",
        ),
        (
            "SELECT pool,kind,family,mod,level,tier FROM affixes",
            "INSERT INTO affixes VALUES(?,?,?,?,?,?)",
        ),
    ] {
        let mut read = db.prepare(sql)?;
        let mut write = tx.prepare(insert)?;
        let count = read.column_count();
        let mut rows = read.query([])?;
        while let Some(row) = rows.next()? {
            if count == 4 {
                let kind = text(row, 0)?;
                ensure!(
                    matches!(
                        kind.as_str(),
                        "base" | "source" | "modifier" | "stat" | "augments" | "uniques" | "skills"
                    ),
                    "Unknown catalog category"
                );
                let mut data: Value = serde_json::from_str(&text(row, 3)?)?;
                scrub(&mut data);
                write.execute(params![
                    kind,
                    text(row, 1)?,
                    text(row, 2)?,
                    data.to_string()
                ])?;
            } else {
                let params = (0..count)
                    .map(|i| row.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                write.execute(rusqlite::params_from_iter(params))?;
            }
        }
    }
    ensure!(
        catalog::summary(&tx)?["source"]["version"].is_string(),
        "Unversioned legacy catalog"
    );
    super::audit_fields(&tx, &["records", "pools", "affixes"])?;
    super::verify(&tx)?;
    tx.commit()?;
    report
        .converted
        .insert("catalog_records".into(), report.counts["catalog"]);
    Ok(())
}
