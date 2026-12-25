//! One typed table for the native workspace, Markdown and structured responses.
use crate::{
    loot::{self, history::History},
    price::{display, unit},
    storage,
    trade::filters::Search,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Column {
    pub title: String,
    pub width: f32,
    pub numeric: bool,
    #[serde(default)]
    pub compact_width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    short: Option<(String, f32)>,
    #[serde(default)]
    pub timestamp: bool,
}
impl Column {
    pub fn text(title: &str, width: f32) -> Self {
        Self {
            title: title.into(),
            width,
            numeric: false,
            compact_width: width,
            short: None,
            timestamp: false,
        }
    }
    pub fn number(title: &str, width: f32) -> Self {
        Self {
            numeric: true,
            ..Self::text(title, width)
        }
    }
    pub fn time(title: &str, width: f32) -> Self {
        Self {
            timestamp: true,
            ..Self::number(title, width)
        }
    }
    pub fn narrow(mut self, width: f32) -> Self {
        self.compact_width = width;
        self
    }
    pub fn abbreviate(mut self, below: f32, header: &str) -> Self {
        self.short = Some((header.to_owned(), below));
        self
    }
    pub fn heading(&self, width: f32) -> String {
        if let Some((short, threshold)) = &self.short
            && width < *threshold
        {
            return short.clone();
        }
        self.title.to_uppercase()
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Cell {
    pub text: String,
    pub value: Option<f64>,
    pub unit: Option<String>,
    pub url: Option<String>,
    pub hint: String,
    pub badge: bool,
}
impl Cell {
    pub fn text(v: impl Into<String>) -> Self {
        Self {
            text: v.into(),
            ..Default::default()
        }
    }
    pub fn amount(v: Option<f64>, text: impl Into<String>, unit: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            value: v.filter(|n| n.is_finite()),
            unit: Some(unit.into()),
            ..Default::default()
        }
    }
    pub fn badge(v: impl Into<String>) -> Self {
        Self {
            text: v.into(),
            badge: true,
            ..Default::default()
        }
    }
    pub fn tip(mut self, s: impl Into<String>) -> Self {
        self.hint = s.into();
        self
    }
    pub fn link(mut self, url: Option<&str>) -> Self {
        self.url = url.map(str::to_owned);
        self
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Row {
    pub id: String,
    pub loot_id: Option<i64>,
    pub cells: Vec<Cell>,
    pub detail: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expanded: bool,
    pub warnings: Vec<String>,
    pub search: Option<Search>,
    pub source: String,
    pub observed: Option<i64>,
    pub ex_value: Option<f64>,
    pub original: Vec<crate::price::Band>,
    pub rank: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market: Option<Box<crate::market::browse::Record>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market_status: Option<String>,
    pub extra_filter: String,
}
impl Row {
    pub fn matches(&self, lower: &str) -> bool {
        lower.split_whitespace().all(|term| {
            self.cells
                .iter()
                .any(|c| c.text.to_lowercase().contains(term))
                || self.extra_filter.to_lowercase().contains(term)
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObservationAction {
    pub name: String,
    pub loot_id: Option<i64>,
    pub key: String,
    pub url: String,
    pub broader_url: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Table {
    pub searches: Vec<loot::Check>,
    pub observations: Vec<ObservationAction>,
    pub title: String,
    pub league: String,
    pub summary: String,
    pub notes: Vec<String>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub can_save: bool,
    pub default_sort: Option<(usize, bool)>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub query: String,
    pub sort: Option<(usize, bool)>,
    pub page: usize,
    pub ids: BTreeSet<String>,
}
impl Selection {
    pub fn filter(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.page = 0
        }
    }
    pub fn sort_by(&mut self, index: usize, numeric: bool) {
        let desc = self
            .sort
            .filter(|(i, _)| *i == index)
            .map_or(numeric, |(_, desc)| !desc);
        self.sort = Some((index, desc));
        self.page = 0;
    }
    pub fn order(&self, table: &Table) -> Vec<usize> {
        use std::cmp::Ordering::*;
        let q = self.query.trim().to_lowercase();
        let mut order: Vec<_> = table
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&q))
            .map(|(i, _)| i)
            .collect();
        if let Some((index, desc)) = self.sort.or(table.default_sort)
            && let Some(column) = table.columns.get(index)
        {
            order.sort_by(|&a, &b| {
                let l = &table.rows[a].cells[index];
                let r = &table.rows[b].cells[index];
                let cmp = if column.numeric {
                    match (l.value, r.value) {
                        (Some(a), Some(b)) => a.total_cmp(&b),
                        (Some(_), None) => return Less,
                        (None, Some(_)) => return Greater,
                        (None, None) => Equal,
                    }
                } else {
                    l.text.to_lowercase().cmp(&r.text.to_lowercase())
                };
                if desc { cmp.reverse() } else { cmp }
            })
        }
        order
    }
    pub fn visible<'a>(&mut self, order: &'a [usize], size: usize) -> &'a [usize] {
        let size = size.max(1);
        self.page = self.page.min(order.len().saturating_sub(1) / size);
        let start = self.page * size;
        &order[start..(start + size).min(order.len())]
    }
    pub fn retain(&mut self, table: &Table) {
        self.ids.retain(|id| table.rows.iter().any(|r| &r.id == id));
    }
}
pub fn escape(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if "\\|`*_[]<>".contains(c) {
            out.push('\\')
        }
        out.push(c)
    }
    out
}
pub fn label(d: &loot::Drop) -> String {
    let mut name = d.name.clone();
    if let Some(n) = d.quantity {
        name.push_str(&format!(" x{n}"))
    }
    if let Some(id) = d.loot_id {
        name.push_str(&format!(" #{id}"))
    }
    name
}
fn drop_row(d: &loot::Drop, at: i64, history: bool) -> Row {
    let value = d.value(at);
    let mut prices = vec![];
    let mut spreads = vec![];
    let mut samples = vec![];
    let mut source = String::new();
    let mut seen = None;
    let mut low = None;
    let mut notes = vec![];
    let mut fx = String::new();
    let mut count = 0u32;
    if let Some(e) = value {
        source = e.source.clone();
        seen = Some(e.observed);
        for b in &e.bands {
            let u = unit(&b.unit);
            prices.push(format!("{} {u}", display(b.median)));
            spreads.push(match (b.low, b.high) {
                (Some(_), Some(_)) if b.sample == Some(1) => "one ask".to_owned(),
                (Some(l), Some(h)) if h == l => "flat".to_owned(),
                (Some(l), Some(h)) => format!("{}–{} {u}", display(l), display(h)),
                _ => "–".to_owned(),
            });
            if let Some(n) = b.sample {
                samples.push(n.to_string());
                count = count.saturating_add(n)
            }
            if e.rate.as_ref().is_some_and(|r| r.unit == b.unit) {
                low = b.low.zip(e.rate.as_ref()).map(|(v, r)| v * r.ex)
            }
        }
        if e.estimate {
            notes.push(if e.source == "base_asks" {
                "base estimate"
            } else {
                "estimate"
            })
        }
        if e.stale || (!e.estimate && at - e.observed >= crate::price::REVIEW_TTL) {
            notes.push("older")
        }
        if e.broader {
            notes.push("broader")
        }
        if e.wide_spread {
            notes.push("wide")
        }
        if e.status == "no_matches" {
            prices.push("no matches".into())
        }
        if let (Some(rate), Some(v)) = (&e.rate, e.ex_value)
            && rate.unit != "ex"
        {
            fx = format!(" ≈ {} Ex", display(v))
        }
    }
    let join = |v: Vec<String>| {
        if v.is_empty() {
            "–".to_owned()
        } else {
            v.join(" / ")
        }
    };
    let text = if prices.is_empty() {
        if d.search.as_ref().is_some_and(|s| s.engine.is_some()) {
            "EE2 search".to_owned()
        } else {
            "unknown".to_owned()
        }
    } else {
        format!(
            "{}{fx}{}",
            join(prices),
            if notes.is_empty() {
                String::new()
            } else {
                format!(" ({})", notes.join(", "))
            }
        )
    };
    let observed = if history { Some(d.observed) } else { seen };
    let time = observed
        .map(|s| format!("{} ago", storage::age(at - s)).replace("now ago", "now"))
        .unwrap_or_else(|| "–".into());
    let tip = seen
        .map(|s| format!("{} · {} UTC", source, storage::timestamp(s)))
        .unwrap_or_else(|| "Search only. No verified listing.".into());
    let mut detail = d.reason.clone();
    if let Some(i) = &d.item {
        detail.push_str(&format!(
            "\n{} · {} · {} · item level {} · quality {}% · sockets {}{}",
            i.rarity,
            i.base,
            i.class,
            i.item_level
                .map_or_else(|| "unknown".into(), |n| n.to_string()),
            i.quality,
            i.sockets
                .count
                .map_or_else(|| "unknown".into(), |n| n.to_string()),
            if i.sockets.occupied {
                " (occupied)"
            } else {
                ""
            }
        ));
        if let Some(n) = i.openings.total {
            detail.push_str(&format!("\nEstimated open affixes {n}"))
        }
        if let Some(variant) = &i.variant {
            detail.push_str(&format!("\nVariant {variant}"))
        }
        if !i.rolls.is_empty() {
            detail.push_str(&format!(
                "\n{}",
                i.rolls
                    .iter()
                    .map(|r| r.line.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        }
    }
    if let Some(e) = value {
        detail.push_str(&format!(
            "\n{tip} · {} confidence · availability unverified",
            e.confidence
        ));
        if let Some(rate) = &e.rate
            && rate.unit != "ex"
        {
            detail.push_str(&format!(
                "\n{} · {} Ex per {} via {} · {}",
                rate.source,
                display(rate.ex),
                unit(&rate.unit),
                rate.route,
                storage::timestamp(rate.observed)
            ))
        }
    }
    let name = label(d);
    let grade = d.substats.points;
    let score = grade
        .map(|n| format!("{}/100", display(n)))
        .unwrap_or_else(|| "–".into());
    let mut cells = vec![
        Cell::text(name).tip(&detail),
        Cell::badge(d.action.label()).tip(&d.reason),
        Cell::amount(grade, score, "points"),
        Cell::amount(d.ex(at), text, "ex").tip(tip).link(d.link(at)),
        Cell::amount(low, join(spreads), "ex"),
        Cell::amount((count > 0).then_some(count as f64), join(samples), "asks"),
        Cell::amount(observed.map(|v| (at - v) as f64), time, "seconds")
            .tip(observed.map(storage::timestamp).unwrap_or_default()),
    ];
    if history {
        cells.insert(1, Cell::text(&d.base));
    }
    Row {
        id: d
            .loot_id
            .map(|id| format!("drop-{id}"))
            .unwrap_or_else(|| d.fingerprint.clone()),
        loot_id: d.loot_id,
        cells,
        detail,
        warnings: d.warnings.clone(),
        search: d.search.clone(),
        source,
        observed,
        ex_value: d.ex(at),
        original: value.map(|v| v.bands.clone()).unwrap_or_default(),
        extra_filter: format!("{} {} {}", d.base, d.rarity, d.reason),
        ..Row::default()
    }
}
fn columns(history: bool) -> Vec<Column> {
    let mut cols = vec![
        Column::text("Item", 159.).narrow(if history { 104. } else { 119. }),
        Column::text("Action", 108.).narrow(if history { 73. } else { 80. }),
        Column::number("Grade", 93.).narrow(if history { 61. } else { 68. }),
        Column::number("Ballpark", 166.).narrow(if history { 103. } else { 117. }),
        Column::number("Spread", 106.).narrow(if history { 62. } else { 72. }),
        Column::number("Samples", 77.)
            .narrow(if history { 42. } else { 56. })
            .abbreviate(54., "ASKS"),
        Column::number(if history { "Saved" } else { "Age" }, 82.).narrow(if history {
            47.
        } else {
            54.
        }),
    ];
    if history {
        cols.insert(1, Column::text("Base", 145.).narrow(75.));
    }
    cols
}
impl Table {
    pub fn retain_observations(&mut self) {
        let keys = self
            .rows
            .iter()
            .filter_map(|row| row.search.as_ref().map(|s| &s.key))
            .collect::<std::collections::BTreeSet<_>>();
        self.observations.retain(|a| keys.contains(&a.key));
    }
    pub fn quick(run: &loot::Run, can_save: bool) -> Self {
        let mut notes = vec![];
        if let Some(top) = &run.standout {
            notes.push(format!(
                "Standout • {} at {} {} is {}× the runner-up.",
                top.name,
                display(top.median),
                unit(&top.unit),
                display(top.ratio)
            ))
        }
        if let Some(n) = &run.price_notice {
            notes.push(n.clone())
        }
        if let Some(base) = run.table.iter().find(|d| d.action == loot::Action::Hold) {
            notes.push(format!("{} · {}", label(base), base.reason));
        }
        if run.private {
            notes.push("Private check. No history saved.".into())
        }
        if run.duplicates + run.skipped + run.unavailable + run.previously_seen.len() > 0 {
            notes.push(format!(
                "{} duplicates · {} already seen · {} skipped · {} unavailable",
                run.duplicates,
                run.previously_seen.len(),
                run.skipped,
                run.unavailable
            ))
        }
        if !run.price_checks.is_empty() {
            notes.push(format!(
                "{} optional Instant Buyout searches. No listings fetched.",
                run.price_checks.len()
            ))
        }
        if run.table.is_empty() {
            notes.push(
                if !run.previously_seen.is_empty() {
                    "All recognized drops are already saved."
                } else {
                    "No recognized drops. Check clipboard history or supply an item file."
                }
                .into(),
            )
        }
        let rows = run
            .table
            .iter()
            .map(|d| drop_row(d, run.at, false))
            .collect();
        Self {
            title: "Loot results".into(),
            league: run.league.clone(),
            summary: format!(
                "{} · {} checked · {} saved · {}",
                run.league,
                run.table.len(),
                run.recorded,
                if run.prices {
                    "local prices only"
                } else {
                    "prices off"
                }
            ),
            notes,
            columns: columns(false),
            rows,
            searches: run.price_checks.clone(),
            observations: if can_save && !run.private {
                run.table
                    .iter()
                    .filter(|d| {
                        d.loot_id.is_some() && d.rarity == "Normal" && d.item_level >= Some(60)
                    })
                    .filter_map(|d| {
                        let s = d.search.as_ref()?;
                        Some(ObservationAction {
                            name: d.name.clone(),
                            loot_id: d.loot_id,
                            key: s.key.clone(),
                            url: s.url.clone(),
                            broader_url: s.broader_url.clone(),
                        })
                    })
                    .collect()
            } else {
                vec![]
            },
            can_save: can_save && !run.private,
            default_sort: None,
        }
    }
    pub fn history(h: &History, at: i64) -> Self {
        let rows = h.items.iter().map(|d| drop_row(d, at, true)).collect();
        Self{title:"Saved drops".into(),league:h.league.clone(),summary:format!("{} · {} · {} saved · {} Ex reported",h.league,h.character.as_deref().unwrap_or("League only"),h.items.len(),h.total_spent_ex),
            notes:vec!["Select two matching versions to compare their rolls. Copying an item never records a purchase.".into()],columns:columns(true),rows,..Default::default()}
    }
    pub fn markdown(&self) -> String {
        let mut text = format!(
            "## {}\n\n{}\n\n",
            escape(&self.title),
            escape(&self.summary)
        );
        for n in &self.notes {
            text.push_str(&format!("- {}\n", escape(n)))
        }
        if self.rows.is_empty() {
            return text;
        }
        text.push_str("\n| ");
        for c in &self.columns {
            text.push_str(&format!("{} | ", escape(&c.title)))
        }
        text.push_str("Details |\n|");
        for _ in 0..=self.columns.len() {
            text.push_str(" --- |")
        }
        text.push('\n');
        for r in &self.rows {
            text.push_str("| ");
            for c in &r.cells {
                let value = escape(&c.text).replace('–', "-");
                if let Some(link) = &c.url
                    && crate::trade::buyout(link, &self.league).is_ok()
                {
                    text.push_str(&format!("[{value}]({link}) | "))
                } else {
                    text.push_str(&format!("{value} | "))
                }
            }
            text.push_str(&escape(r.detail.lines().next().unwrap_or_default()));
            if let Some(at) = r.observed {
                text.push_str(&format!(" {} UTC", storage::timestamp(at)));
            }
            for n in &r.warnings {
                text.push_str(&format!(" {}", escape(n)))
            }
            text.push_str(" |\n");
        }
        for row in self.rows.iter().filter(|r| r.expanded) {
            let label = row
                .cells
                .iter()
                .take(2)
                .map(|c| escape(&c.text))
                .collect::<Vec<_>>()
                .join(" · ");
            text.push_str(&format!("\n### {label}\n\n"));
            for line in row.detail.lines() {
                text.push_str(&format!("- {}\n", escape(line)))
            }
        }
        text
    }
    pub fn packet(&self) -> Result<serde_json::Value> {
        let row_ids: Vec<_> = self.rows.iter().map(|r| r.loot_id).collect();
        let ids: Vec<_> = row_ids.iter().flatten().copied().collect();
        let searches = &self.searches;
        Ok(
            serde_json::json!({"markdown":self.markdown(),"table":self,"count":self.rows.len(),"ids":ids,"row_ids":row_ids,
            "ex_values":self.rows.iter().map(|r|r.ex_value).collect::<Vec<_>>(),"currencies":self.rows.iter().map(|r|r.original.first().map(|b|b.unit.as_str())).collect::<Vec<_>>(),
            "observations":self.observations,"searches":searches,"can_save":self.can_save,"cache_requested":false,"cache":null}),
        )
    }
}
