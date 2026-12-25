//! Player-reviewed asks stay separate from estimates and confirmed transactions.
pub(crate) mod reviews;
use crate::{
    item::{Item, currency},
    storage,
    trade::{self, filters::Search},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const REVIEW_TTL: i64 = 900;
pub const BALLPARK: i64 = 86400;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Observation {
    pub league: String,
    pub key: String,
    pub url: String,
    pub observed_at: String,
    #[serde(default)]
    pub broader: bool,
    pub matches: Option<u32>,
    pub gold_fee: Option<u32>,
    pub asks: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Band {
    pub unit: String,
    pub median: f64,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub sample: Option<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rate {
    pub unit: String,
    pub ex: f64,
    pub observed: i64,
    pub source: String,
    pub route: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Evidence {
    pub source: String,
    pub status: String,
    pub observed_at: String,
    pub observed: i64,
    pub bands: Vec<Band>,
    pub url: Option<String>,
    pub key: Option<String>,
    pub matches: Option<u32>,
    pub gold_fee: Option<u32>,
    pub scope: String,
    pub broader: bool,
    pub stale: bool,
    pub wide_spread: bool,
    pub estimate: bool,
    pub confidence: String,
    pub availability_verified: bool,
    pub ex_value: Option<f64>,
    pub rate: Option<Rate>,
}
impl Evidence {
    pub fn direct(&self) -> bool {
        !self.estimate && !self.broader && self.scope != "base_only" && !self.bands.is_empty()
    }
    pub fn sellable(&self) -> bool {
        self.consistent() && !self.stale
    }
    pub fn consistent(&self) -> bool {
        self.direct() && !self.wide_spread && self.bands.iter().any(|b| b.sample >= Some(3))
    }
    pub fn convert(&mut self, db: &Connection, name: &str, at: i64) -> Result<()> {
        self.ex_value = None;
        self.rate = None;
        let mut sampled = None;
        for band in &self.bands {
            if self.ex_value.is_some() && sampled >= band.sample {
                continue;
            }
            if let Some(rate) = rate(db, name, &band.unit, at)? {
                let ex = band.median * rate.ex;
                if ex.is_finite() && ex > 0. {
                    sampled = band.sample;
                    self.ex_value = Some(ex);
                    self.rate = Some(rate);
                }
            }
        }
        Ok(())
    }
    pub fn age(&self, at: i64) -> String {
        storage::age(at - self.observed)
    }
    pub fn visible(&self, at: i64) -> bool {
        (0..BALLPARK).contains(&(at - self.observed)) && self.scope != "base_only"
    }
    pub fn estimate(
        source: &str,
        stamp: i64,
        unit: &str,
        amount: f64,
        sample: Option<u32>,
    ) -> Self {
        Self {
            source: source.into(),
            status: "estimate".into(),
            observed_at: storage::timestamp(stamp),
            observed: stamp,
            bands: vec![Band {
                unit: unit.into(),
                median: amount,
                low: None,
                high: None,
                sample,
            }],
            url: None,
            key: None,
            matches: sample,
            gold_fee: None,
            scope: "estimate".into(),
            broader: false,
            stale: false,
            wide_spread: false,
            estimate: true,
            confidence: "low".into(),
            availability_verified: false,
            ex_value: None,
            rate: None,
        }
    }
}
pub fn positive(v: f64) -> Result<f64> {
    ensure!(
        v.is_finite() && v > 0. && v.recip().is_finite(),
        "Supply a finite positive price"
    );
    Ok(v)
}
pub fn parse_ask(s: &str) -> Result<(String, f64)> {
    let (u, n) = s.split_once('=').context("Supply asks as UNIT=AMOUNT")?;
    Ok((
        currency(u)?,
        positive(n.trim().parse().context("Use a positive ask amount")?)?,
    ))
}
impl Observation {
    pub fn validate(&self, at: i64) -> Result<Evidence> {
        let stamp = storage::parse_time(&self.observed_at)?;
        ensure!(stamp <= at, "Observation is in the future");
        ensure!(
            self.asks.len() <= 50
                && self.matches.is_none_or(|n| n as usize >= self.asks.len())
                && (!self.asks.is_empty() || self.matches == Some(0) && self.gold_fee.is_none()),
            "Supply up to 50 comparable asks within the result count, or zero matches"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= 32768,
            "Observation too large"
        );
        let scope = trade::scope(&self.league, &self.key, &self.url, self.broader)?;
        let mut groups = BTreeMap::<String, Vec<f64>>::new();
        for ask in &self.asks {
            let (unit, n) = parse_ask(ask)?;
            groups.entry(unit).or_default().push(n);
        }
        let mut wide = false;
        let mut bands = vec![];
        for (unit, mut values) in groups {
            values.sort_by(f64::total_cmp);
            let len = values.len();
            let low = values[0];
            let high = values[len - 1];
            let median = values[(len - 1) / 2] + (values[len / 2] - values[(len - 1) / 2]) / 2.;
            if len >= 3 && high > 2. * low {
                wide = true;
            }
            bands.push(Band {
                unit,
                low: Some(low),
                high: Some(high),
                sample: Some(len as u32),
                median,
            });
        }
        let stale = at - stamp >= REVIEW_TTL;
        let mut e = Evidence {
            source: "saved_asks".into(),
            status: if stale {
                "stale"
            } else if bands.is_empty() {
                "no_matches"
            } else {
                "observed_asks"
            }
            .into(),
            observed_at: storage::timestamp(stamp),
            observed: stamp,
            bands,
            url: Some(self.url.clone()),
            key: Some(self.key.clone()),
            matches: self.matches,
            gold_fee: self.gold_fee,
            scope: scope.into(),
            broader: self.broader,
            stale,
            wide_spread: wide,
            estimate: false,
            confidence: "low".into(),
            availability_verified: false,
            ex_value: None,
            rate: None,
        };
        if e.sellable() {
            e.confidence = "medium".into();
        }
        Ok(e)
    }
}
pub fn record(db: &Connection, sample: &Observation, at: i64) -> Result<Evidence> {
    let e = sample.validate(at)?;
    let saved = serde_json::to_string(sample)?;
    let own = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()?;
    let n=db.execute("INSERT INTO observations(league,search_key,broader,observed,data)
        SELECT ?1,?2,?3,?4,?5 WHERE NOT EXISTS(SELECT 1 FROM observations WHERE league=?1 AND search_key=?2 AND broader=?3 AND observed>?4)
        ON CONFLICT(league,search_key,broader,observed) DO UPDATE SET data=excluded.data WHERE data=excluded.data",
        params![sample.league,sample.key,sample.broader,e.observed,saved])?;
    ensure!(
        n == 1,
        "A different observation already exists at this time or later"
    );
    reviews::index(db, sample)?;
    if let Some(tx) = own {
        tx.commit()?;
    }
    Ok(e)
}
pub fn samples(db: &Connection, name: &str, key: &str, at: i64) -> Result<Vec<Evidence>> {
    let mut list = vec![];
    let mut stmt=db.prepare_cached("SELECT data FROM observations WHERE league=? AND search_key=? AND broader=? AND observed<=? ORDER BY observed DESC LIMIT 1")?;
    for flag in [false, true] {
        let text: Option<String> = stmt
            .query_row(params![name, key, flag, at], |r| r.get(0))
            .optional()?;
        if let Some(text) = text {
            let record: Observation = serde_json::from_str(&text)?;
            ensure!(
                record.league == name && record.key == key && record.broader == flag,
                "Invalid price scope"
            );
            let mut e = record.validate(at)?;
            e.convert(db, name, at)?;
            list.push(e)
        }
    }
    Ok(list)
}
pub fn save_rate(db: &Connection, name: &str, rate: &Rate) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO rates(league,unit,observed,source,rate,route) VALUES(?,?,?,?,?,?)",
        params![
            trade::league(name)?,
            currency(&rate.unit)?,
            rate.observed,
            rate.source,
            positive(rate.ex)?,
            rate.route
        ],
    )?;
    Ok(())
}
/// Higher wins. Freshness within each tier and a stable source name break ties.
/// Both table rendering and direct conversions use this ranking.
pub(crate) fn priority(source: &str) -> u8 {
    match source {
        "unit" => 7,
        "manual" => 6,
        "GGG" => 5,
        "poe.ninja · Currency" => 4,
        "POE2 Scout" => 1,
        s if s.starts_with("overview · ") => 2,
        _ => 3,
    }
}
pub fn rate(db: &Connection, name: &str, unit: &str, at: i64) -> Result<Option<Rate>> {
    Ok(valuation(db, name, unit, at)?.0)
}
pub(crate) fn valuation(
    db: &Connection,
    league: &str,
    unit: &str,
    at: i64,
) -> Result<(Option<Rate>, Option<crate::market::exchange::Instrument>)> {
    let direct = preferred(db, league, unit, at, true)?;
    if direct
        .as_ref()
        .is_some_and(|v| priority(&v.source) >= priority("GGG"))
    {
        return Ok((direct, None));
    }
    let estimate = crate::market::exchange::estimate(db, league, unit, at)?;
    if let Some(row) = &estimate
        && let (Some(ex), Some(observed)) = (row.ex_value, row.observed)
    {
        let source = format!("{} · {}", row.source, row.category);
        if direct
            .as_ref()
            .is_none_or(|d| priority(&source) >= priority(&d.source))
        {
            let rate = Rate {
                unit: unit.into(),
                ex,
                observed,
                source,
                route: row.route.clone(),
            };
            return Ok((Some(rate), estimate));
        }
    }
    if direct.is_some() {
        Ok((direct, None))
    } else {
        Ok((None, estimate))
    }
}
pub(crate) fn preferred(
    db: &Connection,
    name: &str,
    unit: &str,
    at: i64,
    manual: bool,
) -> Result<Option<Rate>> {
    if unit == "ex" {
        return Ok(Some(Rate {
            unit: unit.into(),
            ex: 1.,
            observed: at,
            source: "unit".into(),
            route: "Ex".into(),
        }));
    }
    let mut statement = db.prepare_cached(
        "SELECT rate,observed,source,route FROM rates
        WHERE league=?1 AND unit=?2 AND observed<=?3 AND observed>?4 AND (?5 OR source!='manual')
        AND (source NOT LIKE 'overview · %' OR 1=(SELECT count(DISTINCT rate) FROM rates
            WHERE league=?1 AND unit=?2 AND observed<=?3 AND observed>?4 AND source LIKE 'overview · %'))
        ORDER BY observed DESC,source"
    )?;
    let mut rows = statement.query(params![name, unit, at, at - BALLPARK, manual])?;
    let mut best: Option<Rate> = None;
    while let Some(row) = rows.next()? {
        let source: String = row.get(2)?;
        let ex = row.get(0)?;
        if positive(ex).is_ok()
            && best
                .as_ref()
                .is_none_or(|old| priority(&source) > priority(&old.source))
        {
            best = Some(Rate {
                unit: unit.to_string(),
                ex,
                observed: row.get(1)?,
                source,
                route: row.get(3)?,
            });
        }
    }
    Ok(best)
}
pub fn quote_unique(db: &Connection, name: &str, item: &Item, at: i64) -> Result<Option<Evidence>> {
    let Some(variant) = item.variant.as_deref() else {
        return Ok(None);
    };
    if reviews::ambiguous(db, name, item)? {
        return Ok(None);
    }
    let mut e:Option<Evidence>=db.query_row("SELECT source,observed,unit,amount,listing_count FROM unique_rows WHERE
        league=? AND name=? AND base=? AND variant=? AND corrupted=? AND kind='estimate'
        AND observed<=? AND observed>? AND amount IS NOT NULL AND coalesce(listing_count,1)>0 ORDER BY observed DESC,source,unit,amount LIMIT 1",
        params![name,item.name,item.base,variant,item.corrupted(),at,at-BALLPARK],
        |r|Ok(Evidence::estimate(&r.get::<_,String>(0)?,r.get(1)?,&r.get::<_,String>(2)?,r.get(3)?,r.get(4)?))).optional()?;
    if let Some(v) = e.as_mut() {
        v.convert(db, name, at)?
    }
    Ok(e)
}
pub fn lookup(
    db: &Connection,
    name: &str,
    item: &Item,
    search: &Search,
    at: i64,
) -> Result<Vec<Evidence>> {
    if item.rarity == "Unique" && item.variant.is_none() {
        return Ok(vec![]);
    }
    let mut candidates = samples(db, name, &search.key, at)?;
    if let Some(key) = &search.exact_key
        && key != &search.key
    {
        candidates.extend(samples(db, name, key, at)?);
    }
    if let Some(key) = &search.base_key {
        for mut e in samples(db, name, key, at)?
            .into_iter()
            .filter(|e| !e.broader && !e.bands.is_empty())
        {
            e.estimate = true;
            e.source = "base_asks".into();
            e.confidence = "low".into();
            candidates.push(e)
        }
    }
    if item.rarity == "Unique" && !reviews::ambiguous(db, name, item)? {
        candidates.extend(reviews::market_asks(db, name, item, at)?);
        if let Some(unique) = quote_unique(db, name, item, at)? {
            candidates.push(unique)
        }
    }
    candidates.sort_by_key(|e| {
        (
            !e.visible(at),
            e.stale,
            e.bands.is_empty(),
            e.estimate,
            e.broader,
            e.scope == "estimate",
            std::cmp::Reverse(e.observed),
        )
    });
    Ok(candidates)
}

pub fn display(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    if n.abs() < 0.0001 {
        return format!("{n:.3e}");
    }
    format!("{n:.4}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}
pub fn unit(code: &str) -> String {
    match code {
        "ex" => "Ex",
        "div" => "Div",
        "chaos" => "Chaos",
        "regal" => "Regal",
        "transmute" => "Transmute",
        other => other,
    }
    .to_owned()
}
