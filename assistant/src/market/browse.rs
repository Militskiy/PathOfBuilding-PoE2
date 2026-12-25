//! Build tables from typed records once. A text filter or page change never
//! re-queries the provider or changes a row's full-index price rank.
use super::{
    cache::{self, Status},
    exchange::{self, HISTORY, Instrument},
    http::{EXCHANGE, UNIQUES},
    unique::{self, Unique},
};
use crate::{
    catalog::{self, Base},
    price::{self, Band, Evidence, Observation, display, unit},
    report::{Cell, Column, ObservationAction, Row, Selection, Table},
    storage,
    trade::{
        self,
        filters::{self, Search},
    },
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum Record {
    Unique {
        name: String,
        base: String,
        variant: String,
        corrupted: Option<bool>,
        item_class: String,
        quote: Option<Box<Unique>>,
        review: Option<Evidence>,
    },
    Base {
        #[serde(flatten)]
        base: Base,
        item_level: u32,
        quality: u32,
        sockets: u32,
        samples: Vec<Evidence>,
    },
    Exchange {
        #[serde(flatten)]
        entry: Instrument,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BaseFilter {
    pub level: Option<u32>,
    pub quality: u32,
    pub sockets: u32,
}
fn ex_cell(v: Option<f64>) -> Cell {
    Cell::amount(v, v.map(display).unwrap_or_else(|| "unknown".into()), "ex")
}
fn int(v: Option<u64>) -> Cell {
    Cell::amount(
        v.map(|n| n as f64),
        v.map(|n| n.to_string()).unwrap_or_else(|| "–".into()),
        "count",
    )
}
fn date(t: Option<i64>) -> Cell {
    let utc = t.map(storage::timestamp);
    Cell::amount(
        t.map(|t| t as f64),
        utc.as_deref()
            .and_then(|s| s.get(..16))
            .map(|s| s.replace('T', " "))
            .unwrap_or_else(|| "–".into()),
        "utc",
    )
    .tip(utc.unwrap_or_default())
}
fn original(bands: &[Band]) -> String {
    if bands.is_empty() {
        return "–".into();
    }
    bands
        .iter()
        .map(|b| format!("{} {}", display(b.median), unit(&b.unit)))
        .collect::<Vec<_>>()
        .join(" / ")
}
fn evidence_text(e: &Evidence, at: i64) -> String {
    let scope = if e.broader {
        "Broader"
    } else if e.scope == "refined" {
        "Refined"
    } else {
        "Exact"
    };
    let freshness = if !e.visible(at) {
        "expired"
    } else if e.stale {
        "older than 15 minutes"
    } else {
        "recent"
    };
    let spread = e
        .bands
        .iter()
        .map(|b| {
            format!(
                "{} {} · {}–{} · {} asks",
                display(b.median),
                unit(&b.unit),
                display(b.low.unwrap_or(b.median)),
                display(b.high.unwrap_or(b.median)),
                b.sample.unwrap_or(0)
            )
        })
        .collect::<Vec<_>>()
        .join(" / ");
    format!(
        "{scope} · {freshness} · {} · {}",
        e.observed_at,
        if spread.is_empty() {
            "No matches"
        } else {
            &spread
        }
    )
}
fn ranked(table: &mut Table, col: usize) {
    table.default_sort = Some((col, true));
    let order = Selection::default().order(table);
    for (n, i) in order.into_iter().enumerate() {
        if table.rows[i].ex_value.is_some() {
            let row = &mut table.rows[i];
            row.rank = Some(n + 1);
            row.detail
                .push_str(&format!("\nFull-list price rank #{}", n + 1));
        }
    }
    let mut keys = BTreeSet::new();
    if table.can_save {
        table.observations = table
            .rows
            .iter()
            .filter_map(|row| {
                let s = row.search.as_ref()?;
                if !keys.insert(&s.key) {
                    return None;
                }
                Some(ObservationAction {
                    name: row.cells[0].text.clone(),
                    loot_id: None,
                    key: s.key.clone(),
                    url: s.url.clone(),
                    broader_url: s.broader_url.clone(),
                })
            })
            .collect()
    }
}
/// Only use individual drop observations whose decoded query matches every
/// catalog constraint. In particular an extra roll does not value a plain base.
fn by_tag(db: &Connection, league: &str, at: i64) -> Result<BTreeMap<String, Evidence>> {
    let mut stmt=db.prepare("SELECT o.data FROM observations o JOIN
        (SELECT search_key,max(observed) t FROM observations WHERE league=?1 AND observed<=?2 AND broader=0 GROUP BY search_key) m
        ON o.search_key=m.search_key AND o.observed=m.t WHERE o.league=?1 AND o.broader=0 ORDER BY o.observed")?;
    let mut found = BTreeMap::new();
    for raw in stmt.query_map(params![league, at], |r| r.get::<_, String>(0))? {
        let record: Observation = serde_json::from_str(&raw?)?;
        let mut e = record.validate(at)?;
        if record.league != league || e.broader || e.scope != "matching" || e.bands.is_empty() {
            continue;
        }
        let mut q = trade::buyout(&record.url, league)?;
        trade::canonical(&mut q);
        if q.pointer("/filters/type_filters/filters/rarity/option")
            .and_then(Value::as_str)
            == Some("normal")
            && let Some(tag) = record.key.split('-').nth(2)
        {
            e.convert(db, league, at)?;
            found.insert(tag.to_string(), e);
        }
    }
    Ok(found)
}
pub(super) fn base_counts(db: &Connection, league: &str, at: i64) -> Result<(usize, usize)> {
    let mut all = BTreeSet::new();
    let mut recent = BTreeSet::new();
    for e in by_tag(db, league, at)?.into_values() {
        let q = trade::buyout(e.url.as_deref().unwrap_or_default(), league)?;
        if let Some(level) = q.pointer("/filters/type_filters/filters/ilvl")
            && level["min"] == level["max"]
            && level["min"]
                .as_u64()
                .is_some_and(|n| (60..=100).contains(&n))
            && let Some(name) = q["type"].as_str()
        {
            all.insert(name.to_lowercase());
            if e.visible(at) {
                recent.insert(name.to_lowercase());
            }
        }
    }
    Ok((all.len(), recent.len()))
}
pub fn bases(
    db: &Connection,
    league: &str,
    cat: Option<&Connection>,
    filter: BaseFilter,
    at: i64,
) -> Result<Table> {
    let BaseFilter {
        level,
        quality,
        sockets,
    } = filter;
    ensure!(
        level.is_none_or(|v| (60..=100).contains(&v)) && quality <= 100 && sockets <= 6,
        "Use levels 60–100, quality 0–100 and sockets 0–6"
    );
    let mut table = Table {
        title: "Crafting bases".into(),
        league: trade::league(league)?.into(),
        can_save: true,
        columns: vec![
            Column::text("Base", 167.).narrow(113.),
            Column::text("Class", 116.).narrow(78.),
            Column::number("Drop", 53.).narrow(43.),
            Column::number("iLvl", 52.).narrow(42.),
            Column::number("Ex equiv.", 91.)
                .narrow(67.)
                .abbreviate(75., "EX"),
            Column::number("Original", 105.).narrow(65.),
            Column::text("Evidence", 103.).narrow(72.),
            Column::time("Seen UTC", 122.)
                .narrow(68.)
                .abbreviate(80., "DATE"),
            Column::text("Buyout", 76.)
                .narrow(46.)
                .abbreviate(52., "LINK"),
        ],
        notes: vec![
            concat!(
                "Exact item level. A broader search removes the upper bound. ",
                "Verify quality, sockets and rolls."
            )
            .into(),
        ],
        ..Default::default()
    };
    let Some(cat) = cat else {
        table.summary = "No game catalog. Choose Get data to install the index.".into();
        return Ok(table);
    };
    let _snapshot = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()?;
    let matching = by_tag(db, league, at)?;
    for base in catalog::bases(cat)? {
        let lvl = level.unwrap_or_else(|| base.drop_level.max(60));
        if base.drop_level > lvl {
            continue;
        }
        let search = filters::base(league, &base.name, lvl, quality, sockets)?;
        let mut samples = price::samples(db, league, &search.key, at)?;
        if let Some(m) = search.key.split('-').nth(2).and_then(|k| matching.get(k))
            && m.key.as_ref() != Some(&search.key)
        {
            let mut item = m.clone();
            item.confidence = "low".into();
            samples.push(item)
        }
        samples.sort_by_key(|e| (!e.visible(at), e.broader, std::cmp::Reverse(e.observed)));
        let price = samples.first();
        let value = price.filter(|e| e.visible(at)).and_then(|e| e.ex_value);
        let bands = price.map(|e| e.bands.clone()).unwrap_or_default();
        let seen = price.map(|e| e.observed);
        let status = sample_status(price, at);
        let details = samples
            .iter()
            .map(|e| evidence_text(e, at))
            .collect::<Vec<_>>()
            .join("\n");
        table.rows.push(Row {
            id: format!("{}:{}", search.key, base.item_class),
            cells: vec![
                Cell::text(&base.name),
                Cell::text(&base.item_class),
                int(Some(base.drop_level as u64)),
                int(Some(lvl as u64)),
                ex_cell(value),
                Cell::amount(value, original(&bands), "ex"),
                Cell::badge(status),
                date(seen),
                Cell::text("Open").link(Some(&search.url)),
            ],
            detail: format!(
                "{} · {} · iLvl {lvl} · drops from {}\n\
                 Minimum quality {quality}% · At least {sockets} empty sockets\n{details}",
                base.name, base.item_class, base.drop_level
            ),
            source: price.map_or("Catalog".into(), |e| e.source.clone()),
            observed: seen,
            ex_value: value,
            original: bands,
            search: Some(search),
            expanded: !samples.is_empty() || quality > 0 || sockets > 0,
            market_status: Some(status.to_lowercase()),
            market: Some(Box::new(Record::Base {
                base,
                item_level: lvl,
                quality,
                sockets,
                samples,
            })),
            ..Default::default()
        });
    }
    table.summary = format!(
        "{league} · {} indexed · {} · Quality {quality}%+ · {sockets}+ sockets",
        table.rows.len(),
        level
            .map(|n| format!("iLvl {n}"))
            .unwrap_or_else(|| "First eligible level 60–100".into())
    );
    ranked(&mut table, 4);
    Ok(table)
}
fn sample_status(price: Option<&Evidence>, at: i64) -> &'static str {
    match price {
        None => "Unpriced",
        Some(v) if !v.visible(at) => "Expired",
        Some(v) if v.bands.is_empty() => "No matches",
        Some(v) if v.broader => "Broader",
        Some(v) if v.stale => "Older asks",
        Some(v) if v.scope == "refined" => "Refined",
        _ => "Asks",
    }
}

struct Identity<'a> {
    name: &'a str,
    base: &'a str,
    variant: &'a str,
    corrupted: Option<bool>,
    class: &'a str,
    search: Search,
}
impl Identity<'_> {
    fn row(&self, quote: Option<&Unique>, review: Option<Evidence>, at: i64) -> Row {
        let (ex_value, bands, observed, status, source, detail, count) = if let Some(row) = quote {
            let original = row.amount.map(|median| Band {
                unit: row.unit.clone(),
                median,
                low: None,
                high: None,
                sample: row.listing_count,
            });
            let conversion = row
                .rate
                .as_ref()
                .map(|r| {
                    format!(
                        "\n{} · {} Ex per {} · {}",
                        r.source,
                        display(r.ex),
                        unit(&r.unit),
                        storage::timestamp(r.observed)
                    )
                })
                .unwrap_or_default();
            (
                row.ex_value,
                original.into_iter().collect(),
                Some(row.observed),
                if row.stale {
                    format!("Old {}", row.kind)
                } else if row.amount.is_none() || row.listing_count == Some(0) {
                    "No coverage".into()
                } else {
                    row.kind.clone()
                },
                row.source.clone(),
                format!(
                    "{} · {} · {} {}{}",
                    row.source,
                    row.observed_at,
                    row.amount.map(display).unwrap_or_else(|| "unknown".into()),
                    unit(&row.unit),
                    conversion
                ),
                row.listing_count,
            )
        } else if let Some(e) = &review {
            (
                e.ex_value.filter(|_| e.visible(at)),
                e.bands.clone(),
                Some(e.observed),
                sample_status(Some(e), at).into(),
                e.source.clone(),
                format!(
                    "{} · {}",
                    if e.source == "drop_asks" {
                        "Reviewed drop"
                    } else {
                        "Reviewed search"
                    },
                    evidence_text(e, at)
                ),
                e.matches,
            )
        } else {
            (
                None,
                vec![],
                None,
                "Unpriced".into(),
                "Catalog".into(),
                "No estimate for this item.".into(),
                None,
            )
        };
        let variant = match self.corrupted {
            Some(true) => format!("{} · corrupted", self.variant),
            Some(false) => self.variant.to_owned(),
            None => "–".into(),
        };
        let name = self.name;
        let base = if self.base.is_empty() {
            self.class
        } else {
            self.base
        };
        let identity = quote.map_or(
            if review.is_some() {
                "review"
            } else {
                "catalog"
            },
            |q| &q.kind,
        );
        Row {
            id: format!("{}:{identity}", self.search.key),
            cells: vec![
                Cell::text(name),
                Cell::text(base),
                Cell::text(&variant),
                ex_cell(ex_value),
                Cell::amount(ex_value, original(&bands), "ex"),
                Cell::badge(&status),
                int(count.map(u64::from)),
                date(observed),
                Cell::text("Open").link(Some(&self.search.url)),
            ],
            detail: format!(
                "{name} · {base} · {variant}\n{detail}\nConfirm the variant, rolls and availability in Instant Buyout."
            ),
            search: Some(self.search.clone()),
            source,
            observed,
            ex_value,
            original: bands,
            extra_filter: self.class.into(),
            expanded: quote.is_some() || review.is_some(),
            market_status: Some(status.to_lowercase()),
            market: Some(Box::new(Record::Unique {
                name: name.into(),
                base: self.base.into(),
                variant: self.variant.into(),
                corrupted: self.corrupted,
                item_class: self.class.into(),
                quote: quote.cloned().map(Box::new),
                review,
            })),
            ..Default::default()
        }
    }
}
pub fn uniques(db: &Connection, league: &str, cat: Option<&Connection>, at: i64) -> Result<Table> {
    let mut table = Table {
        title: "Unique index".into(),
        league: trade::league(league)?.into(),
        can_save: true,
        columns: vec![
            Column::text("Unique", 134.).narrow(102.),
            Column::text("Base", 114.).narrow(74.),
            Column::text("Variant", 87.).narrow(58.),
            Column::number("Ex equiv.", 85.)
                .narrow(65.)
                .abbreviate(75., "EX"),
            Column::number("Original", 81.).narrow(68.),
            Column::text("Evidence", 100.).narrow(72.),
            Column::number("Listings", 74.)
                .narrow(45.)
                .abbreviate(51., "LIST"),
            Column::time("Seen UTC", 119.)
                .narrow(66.)
                .abbreviate(80., "DATE"),
            Column::text("Buyout", 74.)
                .narrow(44.)
                .abbreviate(52., "LINK"),
        ],
        notes: vec![
            concat!(
                "Estimates and reviewed asks are separate. ",
                "Verify variants, rolls and availability in Instant Buyout."
            )
            .into(),
        ],
        ..Default::default()
    };
    let _snapshot = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()?;
    let catalog = cat.map(catalog::uniques).transpose()?.unwrap_or_default();
    let classes = catalog
        .iter()
        .map(|(k, v)| (k.to_lowercase(), v.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut seen = BTreeSet::new();
    let mut present = BTreeSet::new();
    for row in unique::read(db, league, "", at)? {
        let key = row.name.to_lowercase();
        if !seen.insert((
            key.clone(),
            row.base.to_lowercase(),
            row.variant.to_lowercase(),
            row.corrupted,
            row.kind.clone(),
        )) {
            continue;
        }
        let search = filters::unique(
            league,
            &row.name,
            &row.base,
            &row.variant,
            Some(row.corrupted),
        )?;
        let item = Identity {
            name: &row.name,
            base: &row.base,
            variant: &row.variant,
            corrupted: Some(row.corrupted),
            class: classes.get(&key).copied().unwrap_or_default(),
            search,
        };
        present.insert(key);
        table.rows.push(item.row(Some(&row), None, at));
    }
    // A provider can add or remove a variant. Reviewed prices outlive the feed.
    for (id, search, sample) in price::reviews::list(db, league, at)? {
        let key = id.name.to_lowercase();
        let item = Identity {
            name: &id.name,
            base: &id.base,
            variant: &id.variant,
            corrupted: id.corrupted,
            class: classes.get(&key).copied().unwrap_or_default(),
            search,
        };
        present.insert(key);
        table.rows.push(item.row(None, Some(sample), at));
    }
    let missing = classes.keys().filter(|k| !present.contains(*k)).count();
    for (name, class) in &catalog {
        if present.contains(&name.to_lowercase()) {
            continue;
        }
        let item = Identity {
            name,
            base: "",
            variant: "",
            corrupted: None,
            class,
            search: filters::unique(league, name, "", "", None)?,
        };
        table.rows.push(item.row(None, None, at));
    }
    table
        .rows
        .sort_by_cached_key(|r| r.cells[0].text.to_lowercase());
    table.summary = format!(
        "{league} · {} indexed · {missing} catalog names without provider or reported prices",
        table.rows.len()
    );
    if cat.is_none() {
        table.summary = format!(
            "{league} · {} observations · No game catalog installed",
            table.rows.len()
        )
    }
    ranked(&mut table, 3);
    Ok(table)
}
pub fn currencies(
    db: &Connection,
    league: &str,
    cat: Option<&Connection>,
    at: i64,
) -> Result<Table> {
    let names = exchange::names(cat)?;
    let mut rows: Vec<_> = exchange::book(db, league, &names, at)?
        .into_values()
        .collect();
    rows.sort_by_cached_key(|r| r.name.to_lowercase());
    let last = cache::coverage(db, league)?
        .get(HISTORY)
        .and_then(|v| v.downloaded)
        .map(storage::timestamp)
        .unwrap_or_else(|| "No completed hour cached".into());
    let mut table = Table {
        title: "Average prices".into(),
        summary: format!(
            "{league} · {} currencies and materials · {last}",
            rows.len()
        ),
        league: league.into(),
        columns: vec![
            Column::text("Currency", 171.).narrow(109.),
            Column::number("Avg Ex", 78.).narrow(62.),
            Column::text("Basis", 101.).narrow(76.),
            Column::text("Range or quotes", 137.)
                .narrow(82.)
                .abbreviate(120., "RANGE"),
            Column::number("Volume", 74.)
                .narrow(55.)
                .abbreviate(65., "VOL"),
            Column::time("Seen UTC", 115.)
                .narrow(73.)
                .abbreviate(80., "DATE"),
            Column::text("Route", 106.).narrow(73.),
        ],
        notes: vec![
            concat!(
                "Select a currency for details. Buy is Ex paid per unit. ",
                "Sell is Ex received. A midpoint expires after 24 hours."
            )
            .into(),
        ],
        ..Default::default()
    };
    for row in rows {
        let date_seen = row.observed;
        let basis = if row.stale {
            "Expired"
        } else {
            match row.basis.as_str() {
                "traded" => "Trade avg",
                "estimate" => "Estimate",
                "midpoint" => "Midpoint",
                "unit" => "Unit",
                _ => "Unpriced",
            }
        };
        let range = match (row.buy, row.sell, row.low, row.high) {
            (Some(buy), Some(sell), _, _) if row.basis == "midpoint" => {
                format!("{} / {}", display(buy), display(sell))
            }
            (_, _, Some(low), Some(high)) => format!("{} – {}", display(low), display(high)),
            _ => "–".into(),
        };
        let value = row.ex_value.filter(|_| row.active(at));
        let extra_filter = format!(
            "{} {} {} {}",
            row.code,
            row.category,
            row.api_id.as_deref().unwrap_or(""),
            row.item_id.as_deref().unwrap_or("")
        );
        let mut detail = format!(
            "{} · {} · {}\n{} · {} · {}",
            row.name, row.code, row.category, basis, row.source, row.route
        );
        for (r, kind) in [
            (Some(&row), "Rate"),
            (row.automatic.as_deref(), "Automatic"),
            (row.fallback.as_deref(), "Fallback"),
        ] {
            if let Some(r) = r {
                if let Some(v) = r.ex_value {
                    detail.push_str(&format!(
                        "\n{kind} · {} Ex · {} · {}",
                        display(v),
                        r.source,
                        r.observed_at.as_deref().unwrap_or("unit")
                    ));
                }
                if let (Some(amount), Some(u)) = (r.amount, r.unit.as_deref()) {
                    detail.push_str(&format!("\nOriginal · {} {}", display(amount), unit(u)));
                }
            }
        }
        if let Some(stamp) = row.quoted_at
            && row.basis != "midpoint"
        {
            detail.push_str(&format!(
                "\nManual override expired · {}",
                storage::timestamp(stamp)
            ));
        }
        let original = row
            .amount
            .zip(row.unit.as_ref())
            .map(|(n, u)| {
                vec![Band {
                    unit: u.clone(),
                    median: n,
                    sample: None,
                    low: None,
                    high: None,
                }]
            })
            .unwrap_or_default();
        table.rows.push(Row {
            id: row.code.clone(),
            cells: vec![
                Cell::text(&row.name),
                ex_cell(value),
                Cell::badge(basis),
                Cell::text(range),
                int(row.volume),
                date(date_seen),
                Cell::text(&row.route),
            ],
            extra_filter,
            detail,
            source: row.source.clone(),
            ex_value: value,
            original,
            observed: row.observed,
            expanded: row.observed.is_some() || row.quoted_at.is_some(),
            market_status: Some(basis.to_lowercase()),
            market: Some(Box::new(Record::Exchange { entry: row })),
            ..Default::default()
        });
    }
    ranked(&mut table, 1);
    Ok(table)
}
pub fn coverage(state: &Status) -> Table {
    let badge = if state.stamp.refreshing {
        "Refreshing"
    } else if state.stamp.observed.is_none() {
        "Not refreshed"
    } else if state.stamp.stale {
        "Stale"
    } else {
        "Current"
    };
    let summary = format!(
        "{} · {badge} · {}{}",
        state.league,
        state
            .stamp
            .refreshed_local
            .as_ref()
            .map(|s| format!("{s} local"))
            .unwrap_or_else(|| "No successful refresh".into()),
        if state.partial {
            " · Partial coverage"
        } else {
            ""
        }
    );
    let mut table = Table {
        title: "Price coverage".into(),
        summary,
        league: state.league.clone(),
        columns: vec![
            Column::text("Category", 157.).narrow(124.),
            Column::text("Provider", 96.).narrow(84.),
            Column::number("Rows", 64.).narrow(55.),
            Column::number("Unpriced", 85.).narrow(68.),
            Column::time("Checked UTC", 133.)
                .narrow(100.)
                .abbreviate(80., "DATE"),
            Column::text("Coverage", 228.).narrow(163.),
        ],
        notes: vec![state.stamp.last_error.clone().unwrap_or_else(|| {
            concat!(
                "Provider estimates and exchange trades have independent dates. ",
                "Saved asks stay local."
            )
            .into()
        })],
        ..Default::default()
    };
    for key in UNIQUES.into_iter().chain([HISTORY]).chain(EXCHANGE) {
        let data = state.categories.get(key);
        let source = if key == HISTORY { "GGG" } else { "poe.ninja" };
        let label = key
            .strip_prefix("Unique")
            .map_or_else(|| key.to_string(), |k| format!("Unique {k}"));
        let seen = data.and_then(|m| m.checked);
        let status = data
            .map(|m| {
                m.failure
                    .as_deref()
                    .unwrap_or(if m.stale { "Stale" } else { "Current" })
            })
            .unwrap_or("No snapshot");
        let downloaded = data
            .and_then(|m| m.downloaded)
            .map(storage::timestamp)
            .unwrap_or_else(|| "–".into());
        table.rows.push(Row {
            id: key.into(),
            source: source.into(),
            observed: seen,
            cells: vec![
                Cell::text(&label),
                Cell::text(source),
                int(data.filter(|m| m.checked.is_some()).map(|m| m.count as u64)),
                int(data
                    .filter(|m| m.checked.is_some())
                    .map(|m| m.unpriced as u64)),
                date(seen),
                Cell::text(status),
            ],
            detail: format!(
                "{label} · {source}\n{status}\nLast observation or hour · {downloaded}"
            ),
            expanded: data.is_some(),
            extra_filter: key.into(),
            ..Default::default()
        });
    }
    table
}
pub fn value(r: &Row) -> Result<Value> {
    let mut data = match r.market.as_deref() {
        Some(Record::Unique {
            quote: Some(quote), ..
        }) => serde_json::to_value(quote)?,
        Some(Record::Base { samples, .. }) => {
            let mut out = serde_json::to_value(&r.market)?;
            if let Some(first) = samples.first() {
                out["bands"] = json!(first.bands);
                out["broader"] = json!(first.broader);
                out["observed_at"] = json!(first.observed_at);
                out["sample_key"] = json!(first.key);
            }
            out
        }
        _ => serde_json::to_value(&r.market)?,
    };
    if let Some(s) = &r.search {
        data["url"] = json!(s.url);
        data["key"] = json!(s.key);
        data["broader_url"] = json!(s.broader_url);
    }
    if let Some(Record::Exchange { entry }) = r.market.as_deref() {
        data["observed_ex_value"] = json!(entry.ex_value);
    }
    data["ex_value"] = json!(r.ex_value);
    data["rank"] = json!(r.rank);
    data["availability_verified"] = json!(false);
    data["status"] = json!(r.market_status);
    Ok(data)
}
