//! Claim, fetch without a write lock, then publish successful categories
//! atomically. Failed categories keep their original observations and ages.
use super::{
    amount,
    exchange::{self, HISTORY, Instrument, Names},
    http::{self, Checked, EXCHANGE, Feed, NINJA, Transport, UNIQUES},
    unique,
};
use crate::{
    catalog,
    price::{self, Rate},
    storage, trade,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const LEASE: i64 = 600;
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Stamp {
    pub refreshed_at: Option<String>,
    pub refreshed_local: Option<String>,
    pub observed: Option<i64>,
    pub age_hours: Option<f64>,
    pub due: bool,
    pub stale: bool,
    pub last_attempt: Option<i64>,
    pub refreshing: bool,
    pub last_error: Option<String>,
    pub enabled: bool,
    pub eligible: bool,
    #[serde(skip)]
    pub partial: bool,
}
fn local(at: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(at, 0).map(|d| d.with_timezone(&Local))
}
pub fn local_text(at: i64) -> String {
    local(at)
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "unknown".into())
}
pub fn stamp(db: &Connection, league: &str, at: i64) -> Result<Stamp> {
    let mut stamp = db
        .query_row(
            "SELECT success,started,finished,failure,enabled FROM market_attempts WHERE league=?",
            [trade::league(league)?],
            |r| {
                let started = r.get::<_, i64>(1)?;
                Ok(Stamp {
                    observed: r.get(0)?,
                    last_attempt: Some(started),
                    last_error: r.get(3)?,
                    enabled: r.get(4)?,
                    refreshing: r.get::<_, Option<i64>>(2)?.is_none()
                        && (0..LEASE).contains(&(at - started)),
                    ..Default::default()
                })
            },
        )
        .optional()?
        .unwrap_or_default();
    let today = local(at).context("Unsupported market date")?.date_naive();
    let earlier = |t: i64| local(t).is_some_and(|d| d.date_naive() < today);
    stamp.due = stamp.observed.is_none_or(earlier);
    stamp.eligible = stamp.enabled
        && stamp.observed.is_some_and(earlier)
        && stamp.last_attempt.is_none_or(earlier)
        && !stamp.refreshing;
    stamp.refreshed_at = stamp.observed.map(storage::timestamp);
    stamp.refreshed_local = stamp.observed.map(local_text);
    stamp.age_hours = stamp.observed.map(|s| (at - s) as f64 / 3600.);
    stamp.stale = stamp.age_hours.is_none_or(|h| !(0.0..=24.).contains(&h));
    let covered:u32 = db.query_row(
        "SELECT count(*) FROM market_feeds WHERE league=? AND checked>? AND checked<=? AND failure IS NULL",
        params![league,at-price::BALLPARK,at],|r|r.get(0))?;
    stamp.partial =
        (covered as usize) < 1 + EXCHANGE.len() + UNIQUES.len() || stamp.last_error.is_some();
    Ok(stamp)
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Coverage {
    pub category: String,
    pub provider: String,
    pub stale: bool,
    pub requested: i64,
    pub checked: Option<i64>,
    pub downloaded: Option<i64>,
    #[serde(skip)]
    pub etag: Option<String>,
    pub expires: Option<i64>,
    pub count: u32,
    pub unpriced: u32,
    pub failure: Option<String>,
}
pub fn coverage(db: &Connection, league: &str) -> Result<BTreeMap<String, Coverage>> {
    let mut stmt = db.prepare(
        "SELECT category,provider,requested,checked,downloaded,etag,expires,count,unpriced,failure
        FROM market_feeds WHERE league=? ORDER BY category",
    )?;
    Ok(stmt
        .query_map([trade::league(league)?], |r| {
            let category: String = r.get(0)?;
            Ok((
                category.clone(),
                Coverage {
                    category,
                    provider: r.get(1)?,
                    stale: false,
                    requested: r.get(2)?,
                    checked: r.get(3)?,
                    downloaded: r.get(4)?,
                    etag: r.get(5)?,
                    expires: r.get(6)?,
                    count: r.get(7)?,
                    unpriced: r.get(8)?,
                    failure: r.get(9)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Status {
    pub league: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    pub refreshed: bool,
    pub downloaded: usize,
    pub partial: bool,
    pub categories: BTreeMap<String, Coverage>,
    pub unique_names: usize,
    pub unique_prices: usize,
    pub unique_index: usize,
    pub bases_with_samples: usize,
    pub bases_with_recent_samples: usize,
    pub unique_catalog: usize,
    pub unique_unpriced: usize,
    pub bases: usize,
    pub base_classes: usize,
    pub min_item_level: u32,
    pub exchange_count: usize,
    pub exchange_priced: usize,
    pub exchange_hour: Option<String>,
    pub exchange_categories: usize,
    pub exchange_errors: Vec<String>,
    pub availability_verified: bool,
}
pub fn status(db: &Connection, league: &str, cat: Option<&Connection>, at: i64) -> Result<Status> {
    let mut categories = coverage(db, league)?;
    for item in categories.values_mut() {
        item.stale = item
            .checked
            .is_none_or(|stamp| !(0..price::BALLPARK).contains(&(at - stamp)));
    }
    let (bases_with_samples, bases_with_recent_samples) =
        super::browse::base_counts(db, league, at)?;
    let bases = cat.map(catalog::bases).transpose()?.unwrap_or_default();
    let unique = cat
        .map(catalog::uniques)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n.to_lowercase())
        .collect::<BTreeSet<_>>();
    let mut priced = BTreeSet::new();
    let mut all = unique.clone();
    let mut unique_prices = 0;
    for row in unique::read(db, league, "", at)? {
        all.insert(row.name.to_lowercase());
        if !row.stale
            && row.amount.is_some()
            && row.listing_count != Some(0)
            && row.kind == "estimate"
        {
            unique_prices += 1;
            priced.insert(row.name.to_lowercase());
        }
    }
    let names = exchange::names(cat)?;
    let exchange = exchange::book(db, league, &names, at)?;
    let stamp = stamp(db, league, at)?;
    Ok(Status {
        league: league.into(),
        partial: stamp.partial,
        bases_with_samples,
        bases_with_recent_samples,
        unique_names: priced.len(),
        unique_prices,
        unique_catalog: unique.len(),
        unique_unpriced: unique.difference(&priced).count(),
        unique_index: all.len(),
        bases: bases.len(),
        base_classes: bases
            .iter()
            .map(|r| &r.item_class)
            .collect::<BTreeSet<_>>()
            .len(),
        min_item_level: 60,
        exchange_count: exchange.len(),
        exchange_priced: exchange.values().filter(|v| v.active(at)).count(),
        exchange_categories: EXCHANGE
            .iter()
            .filter(|&&c| categories.get(c).is_some_and(|f| f.checked.is_some()))
            .count(),
        exchange_hour: categories
            .get(HISTORY)
            .and_then(|f| f.downloaded)
            .map(|at| storage::timestamp(at - at % 3600)),
        exchange_errors: categories
            .values()
            .filter(|f| !UNIQUES.contains(&f.category.as_str()))
            .filter_map(|f| f.failure.clone())
            .collect(),
        categories,
        stamp,
        ..Default::default()
    })
}

struct Claim {
    ticket: String,
    previous: BTreeMap<String, Coverage>,
}
fn claim(db: &mut Connection, league: &str, conditional: bool, at: i64) -> Result<Option<Claim>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = stamp(&tx, league, at)?;
    if state.refreshing || conditional && !state.eligible {
        return Ok(None);
    }
    ensure!(
        state.last_attempt.is_none_or(|s| s <= at),
        "A newer request exists. Check the system clock."
    );
    let ticket = format!(
        "{}-{}-{}",
        std::process::id(),
        at,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    tx.execute("INSERT INTO market_attempts(league,ticket,started) VALUES(?,?,?)
        ON CONFLICT(league) DO UPDATE SET ticket=excluded.ticket,started=excluded.started,finished=NULL",params![league,ticket,at])?;
    let previous = coverage(&tx, league)?;
    tx.commit()?;
    Ok(Some(Claim { ticket, previous }))
}
enum Update {
    Unique(Vec<unique::Unique>, Option<Rate>),
    Exchange(Vec<Instrument>),
    Unchanged,
}
struct Change {
    meta: Coverage,
    update: Option<Update>,
}
fn stage(
    league: &str,
    feed: Feed,
    data: &Value,
    at: i64,
    names: &Names,
) -> Result<(Update, u32, u32)> {
    let category = feed.category();
    match feed {
        Feed::Hour(end) => {
            let items = exchange::hourly(league, data, end, at, names)?;
            let count = items.len() as u32;
            let missing = items.iter().filter(|r| r.ex_value.is_none()).count() as u32;
            Ok((Update::Exchange(items), count, missing))
        }
        Feed::Category(category) if UNIQUES.contains(&category) => {
            let list = unique::overview(league, category, data, at)?;
            let rate = if data["core"]["primary"] == "divine" {
                data["core"]["rates"]
                    .get("exalted")
                    .map(amount)
                    .transpose()?
                    .map(|ex| Rate {
                        unit: "div".into(),
                        observed: at,
                        source: format!("overview · {category}"),
                        ex,
                        route: "Div → Ex".into(),
                    })
            } else {
                None
            };
            let count = list.len() as u32;
            let unpriced = list
                .iter()
                .filter(|v| v.amount.is_none() || v.listing_count == Some(0))
                .count() as u32;
            Ok((Update::Unique(list, rate), count, unpriced))
        }
        Feed::Category(_) => {
            let list = exchange::overview(data, league, category, at)?;
            let count = list.len() as u32;
            let unpriced = list.iter().filter(|v| v.ex_value.is_none()).count() as u32;
            Ok((Update::Exchange(list), count, unpriced))
        }
        Feed::Scout => bail!("Use rates-refresh for POE2 Scout"),
    }
}
fn unchanged(db: &Connection, league: &str, old: &Coverage) -> Result<()> {
    let q = if UNIQUES.contains(&old.category.as_str()) {
        "SELECT count(*) FROM overview_prices WHERE league=? AND category=?"
    } else {
        "SELECT count(*) FROM exchange_rows WHERE league=? AND category=?"
    };
    let n: u32 = db.query_row(q, params![league, old.category], |r| r.get(0))?;
    ensure!(
        n == old.count && n > 0 && old.checked.is_some(),
        "No matching rows for HTTP 304"
    );
    Ok(())
}
fn check(
    db: &Connection,
    league: &str,
    feed: Feed,
    old: &Coverage,
    response: Checked,
    names: &Names,
) -> Result<Change> {
    let mut meta = old.clone();
    meta.requested = response.at;
    meta.failure = None;
    meta.checked = Some(response.at);
    meta.expires = Some(response.expires);
    meta.etag = response.etag;
    let update = if let Some(value) = response.body {
        let (update, count, unpriced) = stage(league, feed, &value, response.at, names)?;
        meta.count = count;
        meta.unpriced = unpriced;
        meta.downloaded = Some(match feed {
            Feed::Hour(end) => end,
            _ => response.at,
        });
        update
    } else {
        ensure!(
            matches!(feed, Feed::Category(_)),
            "A completed hour needs a new digest"
        );
        unchanged(db, league, old)?;
        Update::Unchanged
    };
    Ok(Change {
        meta,
        update: Some(update),
    })
}
fn save_meta(db: &Connection, league: &str, meta: &Coverage) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO market_feeds(league,category,provider,requested,checked,downloaded,etag,expires,count,unpriced,failure)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![league,meta.category,meta.provider,meta.requested,meta.checked,meta.downloaded,meta.etag,meta.expires,meta.count,meta.unpriced,meta.failure])?;
    Ok(())
}
fn publish(db: &Connection, league: &str, change: &Change) -> Result<()> {
    let c = &change.meta;
    let category = c.category.as_str();
    match &change.update {
        Some(Update::Unique(list, rate)) => {
            unique::replace(db, league, category, list)?;
            db.execute(
                "DELETE FROM rates WHERE league=? AND source=?",
                params![league, format!("overview · {category}")],
            )?;
            if let Some(rate) = rate {
                price::save_rate(db, league, rate)?
            }
        }
        Some(Update::Exchange(list)) => exchange::replace(db, league, category, list)?,
        Some(Update::Unchanged) => {
            unchanged(db, league, c)?;
            let at = c.checked.context("Missing validation time")?;
            if UNIQUES.contains(&category) {
                db.execute(
                    "UPDATE overview_prices SET observed=? WHERE league=? AND category=?",
                    params![at, league, category],
                )?;
                db.execute(
                    "UPDATE rates SET observed=? WHERE league=? AND source=?",
                    params![at, league, format!("overview · {category}")],
                )?;
            } else {
                db.execute("UPDATE exchange_rows SET details=json_set(details,'$.observed',?,'$.observed_at',?)
                    WHERE league=? AND category=?",params![at,storage::timestamp(at),league,category])?;
                db.execute(
                    "UPDATE rates SET observed=? WHERE league=? AND source=?",
                    params![at, league, format!("poe.ninja · {category}")],
                )?;
            }
        }
        None => {}
    }
    save_meta(db, league, c)
}

fn complete(
    db: &mut Connection,
    league: &str,
    claim: &Claim,
    changes: &[Change],
    at: i64,
    enabled: bool,
) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ticket = tx.query_row(
        "SELECT ticket FROM market_attempts WHERE league=?",
        [league],
        |r| r.get::<_, String>(0),
    )?;
    ensure!(
        ticket == claim.ticket,
        "A newer refresh superseded these results"
    );
    let mut stamp = None;
    for change in changes {
        publish(&tx, league, change)?;
        if change.update.is_some() {
            stamp = stamp.max(change.meta.checked)
        }
    }
    let errors=tx.prepare("SELECT DISTINCT failure FROM market_feeds WHERE league=? AND failure IS NOT NULL ORDER BY failure")?
        .query_map([league],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let error =
        (!errors.is_empty()).then(|| errors.join(" · ").chars().take(500).collect::<String>());
    tx.execute("UPDATE market_attempts SET finished=?1,success=CASE WHEN success IS NULL OR success<?2 THEN ?2 ELSE success END,
        failure=?3,enabled=max(enabled,?4) WHERE league=?5 AND ticket=?6",params![at,stamp,error,enabled&&stamp.is_some(),league,claim.ticket])?;
    if stamp.is_some() {
        storage::touch(&tx, league, at)?
    }
    tx.commit()?;
    Ok(stamp.is_some())
}
fn fetch_changes(
    db: &Connection,
    api: &dyn Transport,
    claim: &Claim,
    league: &str,
    names: &Names,
    at: i64,
) -> Vec<Change> {
    let end = at - at % 3600;
    let feeds = std::iter::once(Feed::Hour(end))
        .chain(UNIQUES.into_iter().chain(EXCHANGE).map(Feed::Category));
    let mut changes = vec![];
    for feed in feeds {
        let key = feed.category();
        let mut old = claim
            .previous
            .get(key)
            .cloned()
            .unwrap_or_else(|| Coverage {
                category: key.into(),
                provider: feed.provider().into(),
                ..Default::default()
            });
        let now = api.now(at);
        if matches!(feed, Feed::Hour(_)) && old.downloaded == Some(end)
            || matches!(feed, Feed::Category(_))
                && old.expires.is_some_and(|t| t > now)
                && old.checked.is_some_and(|t| t <= now)
                && old.failure.is_none()
        {
            continue;
        }
        let validator = matches!(feed, Feed::Category(_))
            .then_some(old.etag.as_deref())
            .flatten();
        let result = http::fetch(db, api, feed, league, now, validator).and_then(|r| {
            let conditional = r.body.is_none();
            let result = check(db, league, feed, &old, r, names);
            // An invalid 304 must force a full response on the next attempt.
            if conditional && result.is_err() {
                old.etag = None;
            }
            result
        });
        match result {
            Ok(change) => changes.push(change),
            Err(error) => {
                old.requested = now;
                if error.downcast_ref::<http::InvalidValidator>().is_some() {
                    old.etag = None;
                }
                old.failure = Some(error.to_string());
                changes.push(Change {
                    meta: old,
                    update: None,
                })
            }
        }
    }
    // Only try earlier hours for real metadata IDs without any current
    // estimate. Each result must match both the item ID and reporting hour.
    let estimates: BTreeSet<_> = changes
        .iter()
        .filter(|c| c.meta.category != HISTORY)
        .filter_map(|c| match &c.update {
            Some(Update::Exchange(list)) => Some(list),
            _ => None,
        })
        .flatten()
        .filter(|v| v.ex_value.is_some())
        .map(|v| v.code.clone())
        .collect();
    if let Some(Change {
        update: Some(Update::Exchange(list)),
        meta,
    }) = changes.iter_mut().find(|c| c.meta.category == HISTORY)
    {
        let mut missing: Vec<_> = list
            .iter_mut()
            .filter(|r| {
                r.ex_value.is_none()
                    && r.item_id
                        .as_ref()
                        .is_some_and(|id| id.starts_with("Metadata/Items/"))
                    && !estimates.contains(&r.code)
                    && match price::rate(db, league, &r.code, at) {
                        Ok(rate) => rate.is_none(),
                        Err(_) => {
                            meta.failure = Some(
                                "Local conversion unavailable. Check saved rates before backfill."
                                    .into(),
                            );
                            false
                        }
                    }
            })
            .collect();
        for n in 1..=3 {
            if missing.is_empty() {
                break;
            }
            let earlier = end - 3600 * n;
            let response =
                http::fetch(db, api, Feed::Hour(earlier), league, at, None).and_then(|response| {
                    exchange::hourly(
                        league,
                        &response.body.context("Missing earlier exchange hour")?,
                        earlier,
                        at,
                        names,
                    )
                });
            match response {
                Ok(options) => {
                    for r in &mut missing {
                        if let Some(previous) = options.iter().find(|p| {
                            p.code == r.code && p.item_id == r.item_id && p.ex_value.is_some()
                        }) {
                            **r = previous.clone();
                        }
                    }
                    missing.retain(|r| r.ex_value.is_none());
                }
                Err(e) => {
                    meta.failure = Some(format!("Earlier hour unavailable. {e}"));
                    break;
                }
            }
        }
        meta.unpriced = list.iter().filter(|r| r.ex_value.is_none()).count() as u32;
    }
    changes
}
fn finish(
    db: &mut Connection,
    league: &str,
    claim: &Claim,
    changes: &[Change],
    at: i64,
    enabled: bool,
) -> Result<bool> {
    let saved = complete(db, league, claim, changes, at, enabled);
    if saved.is_err() {
        db.execute("UPDATE market_attempts SET finished=?,failure='Publication failed. Previous snapshot preserved.'
            WHERE league=? AND ticket=?",params![at,league,claim.ticket])?;
    }
    saved
}
pub(crate) fn update(
    db: &mut Connection,
    cat: Option<&Connection>,
    api: &dyn Transport,
    league: &str,
    conditional: bool,
    at: i64,
) -> Result<Status> {
    http::valid_league(league)?;
    ensure!(
        !league.eq_ignore_ascii_case("demo"),
        "Demo stays offline. Select a trade league."
    );
    let names = exchange::names(cat)?;
    let Some(claim) = claim(db, league, conditional, at)? else {
        return status(db, league, cat, at);
    };
    let changes = fetch_changes(db, api, &claim, league, &names, at);
    let at = api.now(at);
    let refreshed = finish(db, league, &claim, &changes, at, true)?;
    Ok(Status {
        refreshed,
        downloaded: changes
            .iter()
            .filter(|c| matches!(c.update, Some(Update::Unique(..) | Update::Exchange(_))))
            .count(),
        ..status(db, league, cat, at)?
    })
}
pub fn refresh(home: &Path, league: &str, conditional: bool, at: i64) -> Result<Status> {
    let mut db = storage::open(home, true)?;
    let cat = catalog::open(home)?;
    update(
        &mut db,
        cat.as_ref(),
        &http::Public::new(home)?,
        league,
        conditional,
        at,
    )
}
/// Import one explicitly dated snapshot. This never enables network refreshes.
pub fn import(
    db: &mut Connection,
    cat: Option<&Connection>,
    league: &str,
    data: &Value,
    at: i64,
) -> Result<Status> {
    let observed = http::dated(data, league, at)?;
    let names = exchange::names(cat)?;
    let previous = coverage(db, league)?;
    let mut changes = vec![];
    let mut add = |feed: Feed, v: &Value| -> Result<()> {
        let name = feed.category();
        let prev = previous.get(name);
        ensure!(
            prev.and_then(|m| m.checked).is_none_or(|s| s <= observed),
            "Keep the newer market observation"
        );
        let meta = Coverage {
            category: name.into(),
            provider: feed.provider().into(),
            ..Default::default()
        };
        changes.push(check(
            db,
            league,
            feed,
            &meta,
            Checked {
                at: observed,
                expires: observed,
                etag: None,
                body: Some(v.clone()),
            },
            &names,
        )?);
        Ok(())
    };
    if let Some(digest) = data.get("hour") {
        let end = digest["next_change_id"].as_i64().context("Missing hour")?;
        ensure!(
            previous
                .get(HISTORY)
                .and_then(|m| m.downloaded)
                .is_none_or(|t| t <= end),
            "Keep the newer exchange hour"
        );
        add(Feed::Hour(end), digest)?
    }
    if let Some(feeds) = data.get("categories") {
        for (k, v) in feeds.as_object().context("Expected categories")? {
            let key = UNIQUES
                .into_iter()
                .chain(EXCHANGE)
                .find(|&n| n == k)
                .context("Unknown category")?;
            add(Feed::Category(key), v)?
        }
    }
    ensure!(
        !changes.is_empty(),
        "Supply a completed hour or economy categories"
    );
    let claim = claim(db, league, false, at)?.context("A refresh is in progress")?;
    if claim.previous.iter().any(|(k, f)| {
        changes
            .iter()
            .any(|c| &c.meta.category == k && f.checked > c.meta.checked)
    }) {
        finish(db, league, &claim, &[], at, false)?;
        bail!("A newer snapshot superseded this import")
    }
    let refreshed = finish(db, league, &claim, &changes, at, false)?;
    Ok(Status {
        refreshed,
        downloaded: 0,
        ..status(db, league, cat, at)?
    })
}
pub fn import_overview(db: &mut Connection, league: &str, data: &Value, at: i64) -> Result<usize> {
    let observed = http::dated(data, league, at)?;
    ensure!(
        data["source"] == NINJA,
        "Supply a dated poe.ninja exchange overview"
    );
    let list = exchange::overview(data, league, exchange::SAVED, observed)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    exchange::replace(&tx, league, exchange::SAVED, &list)?;
    storage::touch(&tx, league, at)?;
    tx.commit()?;
    Ok(list.iter().filter(|v| v.amount.is_some()).count())
}

/// A pending refresh is a one-shot intent, never a timer. The console only
/// starts it after flushing the report. The desktop starts after presentation.
pub struct Daily {
    home: std::path::PathBuf,
    pub league: String,
}
impl Daily {
    /// A scheduling error must not suppress a successful local table.
    pub fn schedule(
        home: &Path,
        opt: &crate::loot::Options,
        run: &mut crate::loot::Run,
    ) -> Option<Self> {
        match Self::pending(home, opt, run) {
            Ok(pending) => pending,
            Err(error) => {
                let notice = run.price_notice.get_or_insert_default();
                if !notice.is_empty() {
                    notice.push(' ');
                }
                notice.push_str(&format!(
                    "Could not check the daily market refresh. {error}"
                ));
                None
            }
        }
    }
    pub fn pending(
        home: &Path,
        opt: &crate::loot::Options,
        run: &crate::loot::Run,
    ) -> Result<Option<Self>> {
        if !opt.writes()
            || opt.offline
            || opt.no_prices
            || run.private
            || !run.prices
            || run.table.is_empty()
            || run.source == "loot-history"
            || run.league.eq_ignore_ascii_case("demo")
        {
            return Ok(None);
        }
        let state = stamp(&storage::open(home, false)?, &run.league, run.at)?;
        Ok(state.eligible.then(|| Self {
            home: home.to_owned(),
            league: run.league.clone(),
        }))
    }
    pub fn launch(self) -> Result<()> {
        use std::process::{Command, Stdio};
        let mut cmd = Command::new(std::env::current_exe()?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _child = cmd
            .arg("--home")
            .arg(self.home)
            .args(["market-refresh", "--league", &self.league, "--if-due"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}
