//! Completed hourly volume, separately dated estimates, and explicit two-sided
//! overrides. None of these operations reads or writes a spending ledger.
use super::{amount, label, rows, same_league};
use crate::{
    item,
    price::{self, BALLPARK, Rate},
    storage, trade,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const EX: &str = "Metadata/Items/Currency/CurrencyAddModToRare";
pub const DIV: &str = "Metadata/Items/Currency/CurrencyModValues";
pub const CHAOS: &str = "Metadata/Items/Currency/CurrencyRerollRare";
pub const ORBS: [(&str, &str, &str); 3] = [
    (EX, "ex", "Exalted Orb"),
    (DIV, "div", "Divine Orb"),
    (CHAOS, "chaos", "Chaos Orb"),
];
pub const GGG: &str = "GGG";
pub const HISTORY: &str = "Completed hour";
pub const SAVED: &str = "Saved exchange";
pub type Names = BTreeMap<String, String>;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Instrument {
    pub code: String,
    pub name: String,
    pub category: String,
    pub item_id: Option<String>,
    pub api_id: Option<String>,
    pub source: String,
    pub basis: String,
    pub observed: Option<i64>,
    pub observed_at: Option<String>,
    pub ex_value: Option<f64>,
    pub route: String,
    pub via: Option<String>,
    pub volume: Option<u64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub unit: Option<String>,
    pub amount: Option<f64>,
    pub stale: bool,
    pub buy: Option<f64>,
    pub sell: Option<f64>,
    pub quoted_at: Option<i64>,
    pub automatic: Option<Box<Instrument>>,
    pub fallback: Option<Box<Instrument>>,
    pub availability_verified: bool,
}
impl Instrument {
    pub fn unpriced(code: &str, name: &str, category: &str) -> Self {
        Self {
            code: code.into(),
            name: name.into(),
            category: category.into(),
            basis: "unknown".into(),
            ..Default::default()
        }
    }
    pub fn observe(&mut self, source: &str, basis: &str, at: i64) {
        self.source = source.into();
        self.basis = basis.into();
        self.observed = Some(at);
        self.observed_at = Some(storage::timestamp(at));
    }
    pub fn active(&self, at: i64) -> bool {
        self.ex_value.is_some_and(|v| price::positive(v).is_ok())
            && (self.basis == "unit"
                || self
                    .observed
                    .is_some_and(|stamp| (0..BALLPARK).contains(&(at - stamp))))
    }
    fn weight(&self, at: i64) -> (bool, bool, bool, u8, Option<i64>, std::cmp::Reverse<&str>) {
        let key = match (
            self.basis.as_str(),
            self.source.as_str(),
            self.category.as_str(),
        ) {
            ("unit", ..) => "unit",
            (_, "poe.ninja", "Currency") => "poe.ninja · Currency",
            (_, source, _) => source,
        };
        (
            self.active(at),
            self.ex_value.is_some(),
            self.amount.is_some(),
            price::priority(key),
            self.observed,
            std::cmp::Reverse(&self.category),
        )
    }
}
pub fn code(name: &str) -> String {
    item::currency(name).unwrap_or_else(|_| {
        let s = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        if s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && s.len() <= 80 {
            s
        } else {
            format!("id-{}", &item::hash(name)[..16])
        }
    })
}
pub fn names(catalog: Option<&Connection>) -> Result<Names> {
    let mut list = catalog
        .map(crate::catalog::currency_names)
        .transpose()?
        .unwrap_or_default();
    for (id, _, name) in ORBS {
        list.insert(id.into(), name.into());
    }
    Ok(list)
}
fn identities(names: &Names) -> BTreeMap<String, (String, String)> {
    let mut counts = BTreeMap::<String, usize>::new();
    for n in names.values() {
        *counts.entry(code(n)).or_default() += 1
    }
    names
        .iter()
        .map(|(id, n)| {
            let mut c = code(n);
            if let Some((_, short, _)) = ORBS.iter().find(|(k, _, _)| id == k) {
                c = (*short).into()
            } else if counts[&c] > 1 || ORBS.iter().any(|(_, unit, _)| &c == unit) {
                c = format!("id-{}", &item::hash(id)[..16])
            }
            (id.clone(), (c, n.clone()))
        })
        .collect()
}
fn ratio(pair: &Value, key: &str, a: &str, b: &str) -> Result<Option<(f64, u64)>> {
    let data = &pair[key];
    if key != "volume_traded" && (data.is_null() || data.as_object().is_some_and(|v| v.is_empty()))
    {
        return Ok(None);
    }
    ensure!(
        data.as_object().is_some_and(|map| map.len() == 2),
        "Expected one exchange pair"
    );
    let one = data[a].as_u64().context("Invalid currency quantity")?;
    let other = data[b].as_u64().context("Invalid paired quantity")?;
    Ok(if one == 0 || other == 0 {
        None
    } else {
        Some((other as f64 / one as f64, one))
    })
}
type Markets<'a> = BTreeMap<&'a str, BTreeMap<&'a str, &'a Value>>;
fn pairs<'a>(league: &str, digest: &'a Value, end: i64, at: i64) -> Result<Markets<'a>> {
    trade::league(league)?;
    ensure!(
        end > 0 && end % 3600 == 0 && end <= at && digest["next_change_id"].as_i64() == Some(end),
        "Expected a completed exchange hour"
    );
    let mut pairs = Markets::new();
    for pair in rows(digest, "markets")? {
        if label(&pair["league"])? != league {
            continue;
        }
        let (a, b) = match pair["market_pair"].as_array().map(Vec::as_slice) {
            Some([a, b]) => (label(a)?, label(b)?),
            None if pair.get("market_pair").is_none() => {
                // legacy two-key saved digests
                let keys = pair["volume_traded"]
                    .as_object()
                    .context("Missing volumes")?;
                ensure!(keys.len() == 2, "Invalid market pair");
                let mut it = keys.keys();
                (it.next().unwrap().as_str(), it.next().unwrap().as_str())
            }
            _ => anyhow::bail!("Invalid market pair"),
        };
        ensure!(
            !a.is_empty() && !b.is_empty() && a != b,
            "Invalid market identity"
        );
        ratio(pair, "volume_traded", a, b)?;
        ensure!(
            pairs.entry(a).or_default().insert(b, pair).is_none(),
            "Duplicate market pair"
        );
        pairs.entry(b).or_default().insert(a, pair);
    }
    Ok(pairs)
}
/// Prefer direct trades. A liquid Divine or Chaos pair may bridge a quiet
/// market, but both legs must belong to this league and this exact hour.
pub fn hourly(
    league: &str,
    digest: &Value,
    end: i64,
    at: i64,
    names: &Names,
) -> Result<Vec<Instrument>> {
    let pairs = pairs(league, digest, end, at)?;
    let mut all = names.clone();
    for (id, _, name) in ORBS {
        all.insert(id.into(), name.into());
    }
    for &id in pairs.keys() {
        all.entry(id.into())
            .or_insert_with(|| id.rsplit('/').next().unwrap_or(id).to_owned());
    }
    let ids = identities(&all);
    let mut anchors = BTreeMap::from([(EX, 1.)]);
    let ex = pairs
        .get(EX)
        .context("No Exalted trades for this league and hour")?;
    for anchor in [DIV, CHAOS] {
        if let Some(pair) = ex.get(anchor)
            && let Some((value, _)) = ratio(pair, "volume_traded", anchor, EX)?
        {
            anchors.insert(anchor, value);
        }
    }
    let mut result = vec![];
    for (&id, markets) in &pairs {
        let (code, name) = &ids[id];
        let mut row = Instrument::unpriced(code, name, HISTORY);
        row.item_id = Some(id.into());
        row.observe(GGG, "unknown", end);
        if id == EX {
            row.basis = "unit".into();
            row.ex_value = Some(1.);
            row.route = "Ex".into()
        } else {
            let mut candidates = vec![];
            for (&other, &rate) in &anchors {
                if let Some(pair) = markets.get(other)
                    && let Some((value, volume)) = ratio(pair, "volume_traded", id, other)?
                {
                    candidates.push((other == EX, volume, other, rate, value))
                }
            }
            if let Some((direct, volume, other, rate, value)) =
                candidates.into_iter().max_by_key(|r| (r.0, r.1, r.2))
            {
                let via = ids[other].0.clone();
                row.ex_value = Some(price::positive(value * rate)?);
                row.basis = "traded".into();
                row.volume = Some(volume);
                row.via = Some(via.clone());
                row.unit = Some(via.clone());
                row.amount = Some(value);
                row.route = if direct {
                    format!("{code} → Ex")
                } else {
                    format!("{code} → {} → Ex", price::unit(&via))
                };
                if let (Some((a, _)), Some((b, _))) = (
                    ratio(markets[other], "lowest_ratio", id, other)?,
                    ratio(markets[other], "highest_ratio", id, other)?,
                ) {
                    row.low = Some(a.min(b) * rate);
                    row.high = Some(a.max(b) * rate);
                }
            }
        }
        result.push(row)
    }
    ensure!(
        result.iter().any(|r| r.basis == "traded"),
        "No trades for this league during the completed hour"
    );
    Ok(result)
}
pub fn direct_rates(league: &str, digest: &Value, unit: &str, at: i64) -> Result<Value> {
    let end = digest["next_change_id"]
        .as_i64()
        .context("Missing end time")?;
    let pairs = pairs(league, digest, end, at)?;
    let key = ORBS.iter().find(|o| o.1 == unit).map_or(unit, |o| o.0);
    let mut rates = json!({});
    for (&id, &pair) in pairs
        .get(key)
        .context("No direct trades in the requested unit")?
    {
        let c = ORBS.iter().find(|o| o.0 == id).map_or(id, |o| o.1);
        if let Some((n, _)) = ratio(pair, "volume_traded", id, key)? {
            rates[c] = json!(n.to_string())
        }
    }
    ensure!(
        rates.as_object().is_some_and(|v| !v.is_empty()),
        "No direct trades"
    );
    Ok(json!({"unit":unit,"rates_at":storage::timestamp(end),"rates":rates}))
}

pub fn overview(data: &Value, league: &str, category: &str, stamp: i64) -> Result<Vec<Instrument>> {
    same_league(data, league)?;
    let core = &data["core"];
    same_league(core, league)?;
    let mut names = BTreeMap::new();
    for parent in [core, data] {
        if let Some(items) = parent.get("items") {
            for record in items.as_array().context("Expected currency metadata")? {
                same_league(record, league)?;
                let id = label(&record["id"])?;
                let name = label(&record["name"])?;
                ensure!(
                    names.insert(id, name).is_none_or(|old| old == name),
                    "Ambiguous overview currency"
                );
            }
        }
    }
    let primary = label(&core["primary"])?;
    if category == SAVED {
        ensure!(
            names.contains_key(primary),
            "Missing metadata for primary currency"
        );
    }
    let unit = code(names.get(primary).copied().unwrap_or(primary));
    let rate = if unit == "ex" {
        Some(1.)
    } else {
        core["rates"].get("exalted").map(amount).transpose()?
    };
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for record in rows(data, "lines")? {
        same_league(record, league)?;
        let id = label(&record["id"])?;
        let name = names.get(id).context("Missing currency metadata")?;
        let c = code(name);
        ensure!(seen.insert(c.clone()), "Duplicate overview currency");
        let mut row = Instrument::unpriced(&c, name, category);
        row.api_id = Some(id.into());
        row.observe("poe.ninja", "unknown", stamp);
        if category == SAVED || !record["primaryValue"].is_null() && record["primaryValue"] != 0 {
            let value = amount(&record["primaryValue"])?;
            row.unit = Some(unit.clone());
            row.amount = Some(value);
            row.ex_value = if c == "ex" {
                Some(1.)
            } else {
                rate.map(|n| price::positive(value * n)).transpose()?
            };
            row.basis = if c == "ex" { "unit" } else { "estimate" }.into();
            row.route = if c == "ex" {
                "Ex".into()
            } else if unit == "ex" || c == unit {
                format!("{c} → Ex")
            } else if rate.is_some() {
                format!("{c} → {} → Ex", price::unit(&unit))
            } else {
                format!("{c} → {}", price::unit(&unit))
            };
        }
        result.push(row);
    }
    if unit != "ex"
        && !seen.contains(&unit)
        && let Some(rate) = rate
    {
        let mut row = Instrument::unpriced(
            &unit,
            names.get(primary).copied().unwrap_or(primary),
            category,
        );
        row.observe("poe.ninja", "estimate", stamp);
        row.api_id = Some(primary.into());
        row.ex_value = Some(rate);
        row.amount = Some(1.);
        row.unit = Some(unit.clone());
        row.route = format!("{unit} → Ex");
        result.push(row);
    }
    // Metadata-only instruments remain searchable even in a quiet market.
    for (id, name) in names {
        let c = code(name);
        if seen.insert(c.clone()) && !result.iter().any(|r| r.code == c) {
            let mut row = Instrument::unpriced(&c, name, category);
            row.api_id = Some(id.into());
            row.observe("poe.ninja", "unknown", stamp);
            result.push(row);
        }
    }
    ensure!(
        result.iter().any(|r| r.amount.is_some()),
        "No currency estimates"
    );
    Ok(result)
}
/// Must be called inside the publication transaction. A quiet GGG market
/// retains its real observation hour until it trades again.
pub(crate) fn replace(
    db: &Connection,
    league: &str,
    category: &str,
    data: &[Instrument],
) -> Result<()> {
    let source = if category == HISTORY {
        GGG.to_owned()
    } else if category == "POE2 Scout" {
        category.into()
    } else {
        format!("poe.ninja · {category}")
    };
    if !matches!(category, HISTORY | SAVED) {
        db.execute(
            "DELETE FROM rates WHERE league=? AND source=?",
            params![league, source],
        )?;
        db.execute(
            "DELETE FROM exchange_rows WHERE league=? AND category=?",
            params![league, category],
        )?;
    }
    let mut save = db.prepare_cached(
        "INSERT OR REPLACE INTO exchange_rows(league,category,code,details) VALUES(?,?,?,?)",
    )?;
    for row in data {
        let stamp = row.observed.context("Missing price date")?;
        if category == SAVED {
            // Saved snapshots can be partial. Overwrite only the included
            // instruments, never a later observation or a quote with metadata.
            let previous: Option<String> = db
                .query_row(
                    "SELECT details FROM exchange_rows WHERE league=? AND category=? AND code=?",
                    params![league, category, row.code],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(raw) = previous {
                let old: Instrument = serde_json::from_str(&raw)?;
                if row.amount.is_none() {
                    continue;
                }
                ensure!(
                    old.amount.is_none() || old.observed.is_none_or(|t| t <= stamp),
                    "Keep the newer exchange observation for {}",
                    row.code
                );
                if let Some(alias) = old.api_id.as_deref().and_then(|id| item::currency(id).ok())
                    && !["div", "ex", "chaos"].contains(&alias.as_str())
                    && alias != row.code
                {
                    db.execute(
                        "DELETE FROM rates WHERE league=? AND unit=? AND source=? AND route=?",
                        params![league, alias, source, old.route],
                    )?;
                }
                db.execute(
                    "DELETE FROM rates WHERE league=? AND unit=? AND source=?",
                    params![league, row.code, source],
                )?;
            }
        }
        if category == HISTORY {
            if row.ex_value.is_none() && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM exchange_rows
                WHERE league=? AND category=? AND code=? AND json_extract(details,'$.ex_value') IS NOT NULL)",
                params![league,category,row.code], |r| r.get::<_,bool>(0)
            )? {
                continue
            }
            db.execute(
                "DELETE FROM rates WHERE league=? AND unit=? AND source=?",
                params![league, row.code, source],
            )?;
        }
        save.execute(params![
            league,
            category,
            row.code,
            serde_json::to_string(row)?
        ])?;
        if let Some(ex) = row.ex_value
            && row.code != "ex"
        {
            let mut rate = Rate {
                unit: row.code.clone(),
                ex,
                observed: stamp,
                source: source.clone(),
                route: row.route.clone(),
            };
            price::save_rate(db, league, &rate)?;
            if let Some(alias) = row.api_id.as_deref().and_then(|id| item::currency(id).ok())
                && !["div", "ex", "chaos"].contains(&alias.as_str())
                && alias != rate.unit
                && !data.iter().any(|other| other.code == alias)
            {
                rate.unit = alias;
                price::save_rate(db, league, &rate)?;
            }
        }
    }
    Ok(())
}
/// Keep the provider's original denomination when it has no Ex equivalent.
/// Bridge just one leg through a separately dated direct rate. Never chain
/// arbitrary overviews or combine GGG hourly digests across hours.
fn apply_anchor(db: &Connection, league: &str, row: &mut Instrument, at: i64) -> Result<()> {
    if row.basis == "estimate"
        && row
            .observed
            .is_some_and(|t| (0..BALLPARK).contains(&(at - t)))
        && let (Some(unit), Some(each)) = (row.unit.as_deref(), row.amount)
        && unit != row.code
        && unit != "ex"
        && let Some(anchor) = price::preferred(db, league, unit, at, true)?
        && (row.ex_value.is_none() || anchor.source == "manual")
    {
        row.ex_value = Some(price::positive(each * anchor.ex)?);
        row.route = format!(
            "{} → {} → Ex · {} · {}",
            row.code,
            price::unit(unit),
            anchor.source,
            storage::timestamp(anchor.observed)
        );
        row.via = Some(unit.into());
    }
    Ok(())
}
pub(crate) fn estimate(
    db: &Connection,
    league: &str,
    code: &str,
    at: i64,
) -> Result<Option<Instrument>> {
    let mut stmt=db.prepare_cached(
        "SELECT details FROM exchange_rows WHERE league=? AND code=? AND category NOT IN ('Completed hour','POE2 Scout')"
    )?;
    let mut rows = stmt.query(params![league, code])?;
    let mut result: Option<Instrument> = None;
    while let Some(row) = rows.next()? {
        let mut r: Instrument = serde_json::from_str(&row.get::<_, String>(0)?)?;
        if r.amount.is_none()
            || r.observed
                .is_none_or(|t| !(0..BALLPARK).contains(&(at - t)))
        {
            continue;
        }
        apply_anchor(db, league, &mut r, at)?;
        if result
            .as_ref()
            .is_none_or(|old| r.weight(at) > old.weight(at))
        {
            result = Some(r)
        }
    }
    Ok(result)
}
pub fn book(
    db: &Connection,
    league: &str,
    names: &Names,
    at: i64,
) -> Result<BTreeMap<String, Instrument>> {
    let mut by_code: BTreeMap<String, Instrument> = BTreeMap::new();
    for (id, (code, name)) in identities(names) {
        let mut row = Instrument::unpriced(&code, &name, "Catalog");
        row.item_id = Some(id);
        by_code.insert(code, row);
    }
    for (name, code) in item::currencies() {
        by_code
            .entry(code.clone())
            .or_insert_with(|| Instrument::unpriced(code, name, "Currency"));
    }
    let mut stmt =
        db.prepare("SELECT details FROM exchange_rows WHERE league=? ORDER BY category,code")?;
    let mut rows = stmt.query([trade::league(league)?])?;
    // A unique-only snapshot may supply the only consistent Div conversion.
    // Include it in the exchange view even if a temporary override is active.
    if let Some(rate) = price::preferred(db, league, "div", at, false)?
        && rate.source.starts_with("overview · ")
        && let Some(div) = by_code.get_mut("div")
    {
        div.ex_value = Some(rate.ex);
        div.observe(&rate.source, "estimate", rate.observed);
        div.route = rate.route;
    }
    while let Some(r) = rows.next()? {
        let mut next: Instrument = serde_json::from_str(&r.get::<_, String>(0)?)?;
        apply_anchor(db, league, &mut next, at)?;
        next.stale = (next.ex_value.is_some() || next.amount.is_some())
            && next.basis != "unit"
            && next
                .observed
                .is_none_or(|t| !(0..BALLPARK).contains(&(at - t)));
        if let Some(mut old) = by_code.remove(&next.code) {
            if old.weight(at) > next.weight(at) {
                std::mem::swap(&mut old, &mut next);
            }
            next.item_id = next.item_id.or(old.item_id.clone());
            next.api_id = next.api_id.or(old.api_id.clone());
            if next.category == HISTORY && old.category != "Catalog" {
                next.category.clone_from(&old.category);
            }
            if old.basis == "estimate"
                && old.ex_value.is_some()
                && next
                    .fallback
                    .as_ref()
                    .is_none_or(|f| f.weight(at) < old.weight(at))
            {
                old.fallback = None;
                next.fallback = Some(Box::new(old));
            }
        }
        by_code.insert(next.code.clone(), next);
    }
    if let Some(base) = by_code.get_mut("ex") {
        base.basis = "unit".into();
        base.ex_value = Some(1.);
        base.route = "Ex".into();
        base.stale = false;
    }
    let mut stmt =
        db.prepare("SELECT code,name,observed,buy,sell FROM manual_quotes WHERE league=?")?;
    let mut rows = stmt.query([league])?;
    while let Some(r) = rows.next()? {
        let code: String = r.get(0)?;
        let name: String = r.get(1)?;
        let stamp: i64 = r.get(2)?;
        let buy: f64 = r.get(3)?;
        let sell: f64 = r.get(4)?;
        let row = by_code
            .entry(code.clone())
            .or_insert_with(|| Instrument::unpriced(&code, &name, "Manual"));
        if (0..BALLPARK).contains(&(at - stamp)) {
            let old = std::mem::replace(row, Instrument::unpriced(&code, &name, &row.category));
            row.item_id = old.item_id.clone();
            row.api_id = old.api_id.clone();
            row.automatic = Some(Box::new(old));
            row.observe("manual", "midpoint", stamp);
            row.route = "Buy/sell midpoint in Ex".into();
            row.ex_value = Some(Prices { buy, sell }.midpoint());
        }
        row.buy = Some(buy);
        row.sell = Some(sell);
        row.quoted_at = Some(stamp);
    }
    Ok(by_code)
}
pub struct Prices {
    pub buy: f64,
    pub sell: f64,
}
impl Prices {
    pub fn parse(buy: &str, sell: &str) -> Result<Self> {
        let prices = Self {
            buy: per_unit(buy)?,
            sell: per_unit(sell)?,
        };
        ensure!(
            prices.buy >= prices.sell,
            "Buy is Ex paid. Sell is Ex received. Check quote direction."
        );
        Ok(prices)
    }
    pub fn midpoint(&self) -> f64 {
        self.sell + (self.buy - self.sell) / 2.
    }
}
pub fn per_unit(input: &str) -> Result<f64> {
    let values = input
        .split('/')
        .map(|s| s.trim().parse::<f64>())
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(
        (1..=2).contains(&values.len()) && values.iter().all(|n| (1e-16..=1e16).contains(n)),
        "Supply positive Ex per unit or Ex/quantity"
    );
    price::positive(values[0] / values.get(1).copied().unwrap_or(1.))
}
pub fn quote(
    db: &mut Connection,
    league: &str,
    code: &str,
    names: &Names,
    prices: Option<(&str, &str)>,
    at: i64,
) -> Result<Instrument> {
    ensure!(code != "ex", "Exalted Orbs are the base unit");
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row = book(&tx, league, names, at)?
        .remove(code)
        .context("Choose a supported currency")?;
    ensure!(
        row.quoted_at.is_none_or(|s| s <= at),
        "A newer quote already exists"
    );
    tx.execute(
        "DELETE FROM rates WHERE league=? AND unit=? AND source='manual'",
        params![league, code],
    )?;
    if let Some((buy, sell)) = prices {
        let prices = Prices::parse(buy, sell)?;
        let Prices { buy, sell } = prices;
        tx.execute(
            "INSERT OR REPLACE INTO manual_quotes VALUES(?,?,?,?,?,?)",
            params![league, code, row.name, at, buy, sell],
        )?;
        price::save_rate(
            &tx,
            league,
            &Rate {
                unit: code.into(),
                ex: prices.midpoint(),
                observed: at,
                source: "manual".into(),
                route: "Buy/sell midpoint in Ex".into(),
            },
        )?;
    } else {
        tx.execute(
            "DELETE FROM manual_quotes WHERE league=? AND code=?",
            params![league, code],
        )?;
    }
    storage::touch(&tx, league, at)?;
    let updated = book(&tx, league, names, at)?
        .remove(code)
        .unwrap_or_else(|| Instrument::unpriced(code, &row.name, "Manual"));
    tx.commit()?;
    Ok(updated)
}
