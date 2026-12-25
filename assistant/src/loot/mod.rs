//! League-only Quick Loot. This module has no calculator, account or HTTP dependency.
mod decision;
pub mod history;
mod standout;
use crate::{
    input::{Batch, Entry, HistoryReader, MAX_RECORDS},
    item::{self, Item},
    price::{self, Evidence},
    score::{self, Grade},
    storage,
    trade::{self, filters::Search},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
pub use standout::{Leader, standout};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub enum Source {
    History,
    File(PathBuf),
    Supplied(String),
    Batch(i64),
    Ids(Vec<i64>),
    Recent(u32),
}
impl Source {
    pub fn label(&self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Batch(_) => "pending",
            Self::Ids(_) | Self::Recent(_) => "loot-history",
            _ => "file",
        }
    }
    pub fn replay(&self) -> bool {
        matches!(self, Self::Ids(_) | Self::Recent(_))
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Checks {
    #[default]
    Automatic,
    None,
    Leader,
    All,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Prefer {
    #[default]
    Balanced,
    Gold,
    Shards,
}
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub league: Option<String>,
    pub owner: String,
    pub record: bool,
    pub private: bool,
    pub read_only: bool,
    pub offline: bool,
    pub no_prices: bool,
    pub incremental: bool,
    pub full_history: bool,
    pub last: Option<usize>,
    pub prefer: Prefer,
    pub checks: Checks,
}
impl Options {
    pub fn writes(&self) -> bool {
        self.record && !self.private && !self.read_only
    }
    pub(crate) fn validate(&self, source: &Source) -> Result<()> {
        if let Some(league) = &self.league {
            trade::league(league)?;
        }
        ensure!(
            !self.owner.chars().any(char::is_control) && self.owner.len() <= 256,
            "Invalid character"
        );
        ensure!(
            !self.private || !self.incremental,
            "Private checks cannot use recorded versions"
        );
        ensure!(
            !self.full_history || !self.incremental,
            "Choose one history mode"
        );
        if let Some(last) = self.last {
            ensure!(
                last > 0 && matches!(source, Source::History) && !self.full_history,
                "Last N requires a positive history count without full history"
            )
        }
        if source.replay() {
            ensure!(
                !self.private && !self.record && !self.incremental && !self.full_history,
                "Replay saved items in read-only mode"
            );
        }
        if matches!(self.checks, Checks::All | Checks::Leader) {
            ensure!(
                !self.private && !self.offline && !self.no_prices,
                "Optional price checks require price links and a non-private online mode"
            )
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Sell,
    Keep,
    Hold,
    #[default]
    Review,
    Disenchant,
    Vendor,
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sell => "Sell",
            Self::Keep => "Keep",
            Self::Hold => "Hold",
            Self::Review => "Review",
            Self::Disenchant => "Disenchant",
            Self::Vendor => "Vendor",
        }
    }
    pub fn group(self) -> &'static str {
        match self {
            Self::Sell | Self::Keep | Self::Hold => "save",
            Self::Review => "review",
            Self::Disenchant => "disenchant",
            Self::Vendor => "vendor",
        }
    }
}
/// Optional character-specific evidence. Quick Loot never initializes a calculator.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Assessment {
    pub basis: String,
    pub comparisons: BTreeMap<String, serde_json::Value>,
    pub slot_errors: BTreeMap<String, String>,
    pub slot: Option<String>,
    pub score: Option<f64>,
    pub dps_pct: Option<f64>,
    pub snapshot: i64,
    pub revision: i64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Drop {
    #[serde(default)]
    pub owner: String,
    pub name: String,
    pub base: String,
    pub rarity: String,
    pub item_level: Option<u32>,
    pub indices: Vec<usize>,
    pub fingerprint: String,
    pub loot_id: Option<i64>,
    pub possible_previous_ids: Vec<i64>,
    pub identity_confirmed: bool,
    #[serde(default)]
    pub tracked: bool,
    pub quantity: Option<u64>,
    pub item: Option<Box<Item>>,
    pub substats: Grade,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crafting: Option<Box<crate::craft::Prospect>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salvage: Option<crate::item::Salvage>,
    pub rule_id: String,
    pub action: Action,
    pub reason: String,
    pub search: Option<Search>,
    pub evidence: Vec<Evidence>,
    pub warnings: Vec<String>,
    pub observed: i64,
    pub source: String,
    pub preference: Prefer,
    #[serde(flatten)]
    pub assessment: Option<Box<Assessment>>,
}
impl Drop {
    pub(crate) fn guard_version(&mut self) {
        if !self.possible_previous_ids.is_empty()
            && matches!(self.action, Action::Disenchant | Action::Vendor)
        {
            self.action = Action::Review;
            self.reason = "Possible crafted version. Compare the rolls.".into();
        }
    }
    pub fn value(&self, at: i64) -> Option<&Evidence> {
        self.evidence.first().filter(|e| e.visible(at))
    }
    pub fn ex(&self, at: i64) -> Option<f64> {
        self.value(at).and_then(|v| v.ex_value)
    }
    pub fn link(&self, at: i64) -> Option<&str> {
        self.value(at)
            .and_then(|e| e.url.as_deref())
            .or_else(|| self.search.as_ref().map(|s| s.url.as_str()))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Seen {
    pub loot_id: i64,
    pub indices: Vec<usize>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Check {
    pub indices: Vec<usize>,
    pub item_keys: Vec<String>,
    pub name: String,
    pub loot_id: Option<i64>,
    #[serde(flatten)]
    pub search: Search,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Run {
    pub league: String,
    pub character: Option<String>,
    pub mode: String,
    pub source: String,
    pub offline: bool,
    pub prices: bool,
    pub private: bool,
    pub incremental: bool,
    pub at: i64,
    pub table: Vec<Drop>,
    pub recorded: usize,
    pub skipped: usize,
    pub unavailable: usize,
    pub duplicates: usize,
    pub previously_seen: Vec<Seen>,
    pub standout: Option<Leader>,
    pub price_checks: Vec<Check>,
    pub price_notice: Option<String>,
}
impl Run {
    pub fn json(&self) -> Result<serde_json::Value> {
        let mut raw = serde_json::to_value(self)?;
        raw["checked"] = self.table.len().into();
        for group in ["save", "review", "disenchant", "vendor"] {
            let entries: Vec<_> = self
                .table
                .iter()
                .filter(|d| d.action.group() == group)
                .collect();
            raw["counts"][group] = entries.len().into();
            raw[group] = serde_json::to_value(entries)?;
        }
        for (row, d) in raw["table"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(&self.table)
        {
            row["drop_source"] = d.source.clone().into();
            row["drop_observed"] = d.observed.into();
            row["points"] = serde_json::json!(d.substats.points);
            row["bands"] = serde_json::json!([]);
            if let Some(value) = d.value(self.at) {
                for (k, v) in serde_json::to_value(value)?.as_object().unwrap() {
                    row[k] = v.clone();
                }
            }
            if let Some(s) = &d.search {
                row["search_url"] = s.url.clone().into();
                row["engine"] = serde_json::json!(s.engine);
            }
        }
        Ok(raw)
    }
}
pub fn read(
    db: &Connection,
    name: &str,
    owner: &str,
    source: &Source,
    reader: &mut dyn HistoryReader,
) -> Result<Batch> {
    trade::league(name)?;
    match source {
        Source::History => reader.read_once(),
        Source::File(path) => Batch::file(path),
        Source::Supplied(text) => Batch::supplied(text),
        Source::Batch(id) => {
            let json: String = db
                .query_row(
                    "SELECT entries FROM batches WHERE id=? AND league=? AND state='pending'",
                    params![id, name],
                    |r| r.get(0),
                )
                .optional()?
                .context("No such pending batch in this league")?;
            Ok(Batch {
                entries: serde_json::from_str(&json)?,
                ..Default::default()
            })
        }
        Source::Ids(ids) => history::replay(db, name, owner, ids),
        Source::Recent(limit) => {
            ensure!(
                *limit > 0 && (*limit as usize) <= MAX_RECORDS,
                "Choose a positive count up to 2000"
            );
            let ids = db
                .prepare(
                    "SELECT id FROM drops WHERE league=? AND (owner='' OR owner=?) ORDER BY id DESC LIMIT ?",
                )?
                .query_map(params![name, owner, limit], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            history::replay(db, name, owner, &ids)
        }
    }
}
pub fn run(
    home: &Path,
    opt: &Options,
    source: Source,
    reader: &mut dyn HistoryReader,
    at: i64,
) -> Result<Run> {
    opt.validate(&source)?;
    let preview = storage::open(home, false)?;
    let name = storage::resolve(&preview, opt.league.as_deref())?;
    // Resolve league, input and options before opening a writer. No database lock during a Windows request.
    let mut batch = read(&preview, &name, &opt.owner, &source, reader)?;
    if let Some(n) = opt.last {
        batch.entries.truncate(n)
    }
    ensure!(
        batch.entries.len() <= MAX_RECORDS,
        "Too many items in one batch"
    );
    let write = opt.writes() && !batch.entries.is_empty();
    let mut db = if write {
        drop(preview);
        storage::open(home, true)?
    } else {
        preview
    };
    let tx = db.transaction_with_behavior(if write {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    })?;
    let result = evaluate(
        &tx,
        opt,
        &source,
        batch,
        name,
        at,
        &crate::catalog::LootIndex::new(home),
    )?;
    if write {
        storage::touch(&tx, &result.league, at)?;
    }
    tx.commit()?;
    Ok(result)
}
fn evaluate(
    db: &Connection,
    opt: &Options,
    source: &Source,
    batch: Batch,
    name: String,
    at: i64,
    catalog: &crate::catalog::LootIndex<'_>,
) -> Result<Run> {
    let incremental =
        opt.incremental || (matches!(source, Source::History) && opt.writes() && !opt.full_history);
    let mut run = Run {
        league: name.clone(),
        character: (!opt.owner.is_empty()).then(|| opt.owner.clone()),
        mode: "quick".into(),
        source: source.label().into(),
        offline: true,
        prices: !opt.no_prices,
        private: opt.private,
        incremental,
        at,
        skipped: batch.skipped,
        unavailable: batch.unavailable,
        ..Run::default()
    };
    let rules = storage::rules(db)?;
    let mut unique = Vec::<(Entry, String, Vec<usize>)>::new();
    let mut positions = HashMap::<String, usize>::new();
    for (i, entry) in batch.entries.into_iter().enumerate() {
        let key = match &entry {
            Entry::Item { item, .. } => item.id(),
            Entry::Currency { code, quantity } => format!("stack-{code}-{quantity:?}"),
        };
        let identity = match &entry {
            Entry::Item {
                saved: Some(saved), ..
            } => format!("id-{}", saved.id),
            _ => key.clone(),
        };
        if let Some(&j) = positions.get(&identity) {
            unique[j].2.push(i + 1);
            run.duplicates += 1;
            continue;
        }
        positions.insert(identity, unique.len());
        unique.push((entry, key, vec![i + 1]));
    }
    // Windows returns newest first. Insert older versions first so IDs preserve chronology.
    if matches!(source, Source::History) {
        unique.reverse()
    }
    for (entry, key, indices) in unique {
        let mut d = Drop {
            fingerprint: key.clone(),
            indices,
            observed: at,
            source: run.source.clone(),
            preference: opt.prefer,
            ..Default::default()
        };
        match entry {
            Entry::Currency { code, quantity } => {
                d.action = Action::Keep;
                d.name = code.clone();
                d.quantity = quantity;
                d.rarity = "Currency".into();
                d.reason = "Currency or material. Balance unchanged.".into();
                refresh_stack(db, &name, &mut d, opt, at)?;
            }
            Entry::Item { item, saved } => {
                d.owner = saved
                    .as_ref()
                    .map_or_else(|| opt.owner.clone(), |s| s.owner.clone());
                let existing = if let Some(s) = saved {
                    Some(s.id)
                } else if opt.private {
                    None
                } else {
                    history::find(db, &name, &opt.owner, &key)?
                };
                if incremental && let Some(id) = existing {
                    run.previously_seen.push(Seen {
                        loot_id: id,
                        indices: d.indices,
                    });
                    continue;
                }
                d.loot_id = existing;
                if !opt.private {
                    d.possible_previous_ids =
                        history::earlier(db, &name, &d.owner, &item, existing)?;
                }
                d.name = item.name.clone();
                d.base = item.base.clone();
                d.rarity = item.rarity.clone();
                d.item_level = item.item_level;
                d.substats = score::grade(&item, &rules);
                d.salvage = item.salvage_info();
                d.rule_id =
                    item::hash(&serde_json::to_string(&rules.get(&item.kind))?)[..12].to_owned();
                refresh_item(
                    db,
                    &name,
                    &mut d,
                    &item,
                    opt,
                    at,
                    ItemData {
                        catalog,
                        rules: &rules,
                    },
                )?;
                d.item = Some(item);
                if opt.writes() && existing.is_none() {
                    d.loot_id = Some(history::insert(db, &name, &opt.owner, &d)?);
                    run.recorded += 1;
                }
            }
        }
        run.table.push(d);
    }
    summarize(run, opt)
}
fn refresh_stack(db: &Connection, name: &str, d: &mut Drop, opt: &Options, at: i64) -> Result<()> {
    d.evidence.clear();
    if !opt.no_prices
        && let Some(n) = d.quantity
    {
        let (rate, estimate) = price::valuation(db, name, &d.name, at)?;
        let mut evidence = if let Some(row) = estimate
            && let (Some(unit), Some(each), Some(stamp)) = (row.unit, row.amount, row.observed)
        {
            Evidence::estimate(
                &row.source,
                stamp,
                &unit,
                price::positive(each * n as f64)?,
                None,
            )
        } else if let Some(r) = &rate {
            Evidence::estimate(&r.source, r.observed, &d.name, n as f64, None)
        } else {
            return Ok(());
        };
        evidence.ex_value = rate
            .as_ref()
            .map(|r| n as f64 * r.ex)
            .filter(|v| v.is_finite() && *v > 0.);
        evidence.rate = rate;
        d.evidence.push(evidence);
    }
    Ok(())
}
struct ItemData<'a> {
    catalog: &'a crate::catalog::LootIndex<'a>,
    rules: &'a score::Rules,
}
fn refresh_item(
    db: &Connection,
    name: &str,
    d: &mut Drop,
    item: &Item,
    opt: &Options,
    at: i64,
    data: ItemData<'_>,
) -> Result<()> {
    let ItemData { catalog, rules } = data;
    d.warnings.clear();
    if matches!(item.rarity.as_str(), "Rare" | "Magic") {
        let result = catalog
            .connection()
            .and_then(|index| crate::craft::assess(item, index, &d.substats, rules, None));
        let prospect = match result {
            Ok(v) => v,
            Err(_) => {
                d.warnings.push("The local catalog could not be read. Showing only the crafting checks available without it. Refresh the catalog and retry.".into());
                crate::craft::assess(item, None, &d.substats, rules, None)?
            }
        };
        d.crafting = Some(Box::new(prospect));
    }
    d.evidence.clear();
    d.search = if opt.no_prices {
        None
    } else {
        trade::filters::loot(name, item, true)?
    };
    if let Some(s) = &d.search {
        match price::lookup(db, name, item, s, at) {
            Ok(e) => d.evidence = e,
            Err(_) => d
                .warnings
                .push("Invalid price evidence. Recheck the market.".into()),
        }
    }
    let tracked: Option<String> = db
        .prepare_cached("SELECT tab FROM owned WHERE league=? AND fingerprint=? LIMIT 1")?
        .query_row(params![name, d.fingerprint], |r| r.get(0))
        .optional()?;
    let level = if item.rarity == "Normal" && item.item_level >= Some(70) {
        match catalog.find(&item.base) {
            Ok(level) => level,
            Err(_) => {
                d.warnings
                    .push("Catalog unavailable. Refresh before deciding on this base.".into());
                None
            }
        }
    } else {
        None
    };
    d.tracked = tracked.is_some();
    decision::advise(d, item, tracked.as_deref(), at, level);
    if matches!(d.action, Action::Disenchant | Action::Vendor)
        && let Some(view) = &d.crafting
        && view.promising
    {
        d.action = Action::Review;
        d.reason="An eligible affix could reach the keep threshold. Check the possible rolls before spending.".into();
    }
    Ok(())
}
/// Reprice the actual batch in memory. Transient rows, indices, versions and IDs survive.
pub fn reprice(home: &Path, previous: &Run, opt: &Options, at: i64) -> Result<Run> {
    ensure!(
        opt.league.as_ref().is_none_or(|l| l == &previous.league)
            && opt.private == previous.private
            && !opt.no_prices
            && previous.prices,
        "Price request no longer matches the open batch"
    );
    let mut db = storage::open(home, false)?;
    let tx = db.transaction()?;
    let mut run = previous.clone();
    run.at = at;
    let catalog = crate::catalog::LootIndex::new(home);
    let rules = storage::rules(&tx)?;
    for d in &mut run.table {
        if let Some(item) = d.item.take() {
            refresh_item(
                &tx,
                &run.league,
                d,
                &item,
                opt,
                at,
                ItemData {
                    catalog: &catalog,
                    rules: &rules,
                },
            )?;
            d.item = Some(item);
        } else {
            refresh_stack(&tx, &run.league, d, opt, at)?;
        }
    }
    tx.commit()?;
    summarize(run, opt)
}
pub(crate) fn summarize(mut run: Run, opt: &Options) -> Result<Run> {
    let at = run.at;
    let name = run.league.clone();
    run.price_checks.clear();
    run.price_notice = None;
    run.offline = true;
    run.previously_seen.sort_by_key(|s| s.indices[0]);
    run.table.sort_by(|a, b| {
        match (a.ex(at), b.ex(at)) {
            (Some(x), Some(y)) => y.total_cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.indices[0].cmp(&b.indices[0]),
        }
        .then_with(|| a.indices[0].cmp(&b.indices[0]))
    });
    run.standout = standout(&run.table, at);
    if !opt.offline && !opt.no_prices && !opt.private && opt.checks != Checks::None {
        let mut groups = BTreeMap::<String, Check>::new();
        for d in &run.table {
            let Some(s) = &d.search else { continue };
            if opt.checks == Checks::Automatic
                && (run.standout.is_some()
                    || s.engine.is_none()
                    || d.value(at)
                        .is_some_and(|e| !e.bands.is_empty() || e.status == "no_matches"))
            {
                continue;
            }
            let job = groups
                .entry(trade::search_key(&s.url, &name)?)
                .or_insert_with(|| Check {
                    indices: vec![],
                    item_keys: vec![],
                    name: d.name.clone(),
                    loot_id: d.loot_id,
                    search: s.clone(),
                });
            job.indices.extend(&d.indices);
            if !job.item_keys.contains(&s.key) {
                job.item_keys.push(s.key.clone())
            }
        }
        run.price_checks = groups.into_values().collect();
        for job in &mut run.price_checks {
            job.indices.sort_unstable()
        }
        run.price_checks.sort_by_key(|j| j.indices[0]);
        if opt.checks == Checks::Leader && run.price_checks.len() > 1 {
            if let Some(top) = &run.standout {
                run.price_checks
                    .retain(|c| c.indices.contains(&top.indices[0]));
            } else {
                run.price_checks.clear();
                run.price_notice =
                    Some("No clear leader. Choose an item or request all searches.".into());
            }
        }
        run.offline = run.price_checks.is_empty();
    }
    Ok(run)
}
