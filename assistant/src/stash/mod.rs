//! Pending imports never participate in ownership or spending decisions.
//! Currency counts are absolute observations within one tab.
mod grid;
pub mod vision;
use crate::{
    input::{self, Batch, Entry},
    item::{self, Item},
    price, score, storage, trade,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub type Balances = BTreeMap<String, u64>;
pub type Changes = BTreeMap<String, (Option<u64>, u64)>;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Review {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_size: Option<[u32; 2]>,
    #[serde(default)]
    pub uncertain: Vec<Value>,
    #[serde(default)]
    pub lines_seen: usize,
    #[serde(default)]
    pub note: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub positions: BTreeMap<usize, ([u32; 2], String)>,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default)]
    pub unavailable: usize,
    #[serde(default)]
    pub duplicates: usize,
}

#[derive(Debug)]
pub struct Pending {
    pub batch: Option<i64>,
    pub league: String,
    pub tab: String,
    pub source: String,
    pub observed: i64,
    pub entries: Vec<Entry>,
    pub review: Review,
}
pub fn check_tab(league: &str, tab: &str) -> Result<()> {
    trade::league(league)?;
    ensure!(
        !tab.trim().is_empty()
            && tab.trim() == tab
            && tab.len() <= 128
            && !tab.chars().any(char::is_control),
        "Choose a non-empty stash tab"
    );
    Ok(())
}
pub fn preview(entry: &Entry, raw: bool) -> Value {
    match entry {
        Entry::Item { item, .. } => {
            let mut view = json!({"kind":"item","name":item.name,"base":item.base,"slots":item::slots(&item.kind),
                "stats":item.stats,"rarity":item.rarity,"item_level":item.item_level,"restricted":item.restricted});
            if raw {
                view["raw"] = json!(item.raw);
            }
            view
        }
        Entry::Currency { code, quantity } => {
            json!({"kind":"currency","code":code,"quantity":quantity})
        }
    }
}
impl Pending {
    pub fn packet(&self, raw: bool) -> Value {
        let rows: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let mut row = preview(e, raw);
                row["index"] = json!(i + 1);
                if let Some((pos, name)) = self.review.positions.get(&i) {
                    row["center"] = json!(pos);
                    row["name"] = json!(name);
                }
                row
            })
            .collect();
        let mut data = json!(&self.review);
        data.as_object_mut().unwrap().remove("positions");
        data["pending"] = json!(rows);
        data["batch"] = json!(self.batch);
        data["league"] = json!(self.league);
        data["tab"] = json!(self.tab);
        data["source"] = json!(self.source);
        data["created"] = json!(storage::timestamp(self.observed));
        data
    }
}
pub fn stage(
    db: &mut Connection,
    league: &str,
    tab: &str,
    source: &str,
    batch: Batch,
    mut review: Review,
    at: i64,
) -> Result<Pending> {
    check_tab(league, tab)?;
    ensure!(
        batch.entries.len() <= input::MAX_RECORDS,
        "Too many items in one batch"
    );
    ensure!(
        matches!(source, "history" | "file" | "image"),
        "Unsupported stash source"
    );
    review.skipped = batch.skipped;
    review.unavailable = batch.unavailable;
    let positions = std::mem::take(&mut review.positions);
    let mut keys = BTreeSet::new();
    let mut entries = vec![];
    for (i, e) in batch.entries.into_iter().enumerate() {
        let key = match &e {
            Entry::Item { item, .. } => item::fingerprint(&item.raw),
            Entry::Currency { code, quantity } => format!("{}:{quantity:?}", item::currency(code)?),
        };
        if !keys.insert(key) {
            review.duplicates += 1;
            continue;
        }
        if let Some(pos) = positions.get(&i) {
            review.positions.insert(entries.len(), pos.clone());
        }
        entries.push(e);
    }
    let id = if entries.is_empty() {
        None
    } else {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO batches(league,tab,source,observed,state,entries,review)
            VALUES(?,?,?,?,'pending',?,?)",
            params![
                league,
                tab,
                source,
                at,
                serde_json::to_string(&entries)?,
                serde_json::to_string(&review)?
            ],
        )?;
        let id = tx.last_insert_rowid();
        storage::touch(&tx, league, at)?;
        tx.commit()?;
        Some(id)
    };
    Ok(Pending {
        batch: id,
        league: league.into(),
        tab: tab.into(),
        source: source.into(),
        observed: at,
        entries,
        review,
    })
}
pub fn review(db: &Connection, league: &str, id: i64) -> Result<Pending> {
    let (tab,source,observed,entries,meta)=db.query_row(
        "SELECT tab,source,observed,entries,review FROM batches WHERE league=? AND id=? AND state='pending'",
        params![trade::league(league)?,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))
        .optional()?.context("No such pending batch in this league")?;
    Ok(Pending {
        batch: Some(id),
        league: league.into(),
        tab,
        source,
        observed,
        entries: serde_json::from_str(&entries)?,
        review: serde_json::from_str(&meta)?,
    })
}
pub fn discard(db: &Connection, league: &str, id: i64) -> Result<Value> {
    let n = db.execute(
        "DELETE FROM batches WHERE league=? AND id=? AND state='pending'",
        params![trade::league(league)?, id],
    )?;
    ensure!(n == 1, "No such pending batch in this league");
    Ok(json!({"discarded":id}))
}
pub fn remove(db: &Connection, league: &str, id: i64) -> Result<Value> {
    let n = db.execute(
        "DELETE FROM owned WHERE league=? AND id=?",
        params![trade::league(league)?, id],
    )?;
    ensure!(n == 1, "No such stash item in this league");
    Ok(json!({"removed":id}))
}
pub fn counts(values: &[String]) -> Result<Balances> {
    let mut out = Balances::new();
    for token in values {
        let (code, n) = token.split_once('=').context("Use CODE=COUNT")?;
        ensure!(
            out.insert(item::currency(code)?, input::quantity(n)?)
                .is_none(),
            "Multiple counts for one currency"
        );
    }
    Ok(out)
}
fn set_counts(
    db: &Connection,
    league: &str,
    tab: &str,
    counts: &Balances,
    source: &str,
    at: i64,
) -> Result<Changes> {
    check_tab(league, tab)?;
    let mut updated = Changes::new();
    for (code, &n) in counts {
        ensure!(
            item::currency(code)? == *code && n <= 999_999_999_999,
            "Invalid currency count"
        );
        let old:Option<u64>=db.query_row(
            "SELECT quantity FROM currency_log WHERE league=? AND tab=? COLLATE STASH_CASE AND code=? ORDER BY id DESC LIMIT 1",
            params![league,tab,code],|r|r.get::<_,i64>(0)).optional()?.map(u64::try_from).transpose()?;
        if old == Some(n) {
            continue;
        }
        db.execute("INSERT INTO currency_log(league,tab,code,quantity,observed,source) VALUES(?,?,?,?,?,?)",
            params![league,tab,code,i64::try_from(n)?,at,source])?;
        updated.insert(code.clone(), (old, n));
    }
    if !updated.is_empty() {
        storage::touch(db, league, at)?
    }
    Ok(updated)
}
pub fn correct(
    db: &mut Connection,
    league: &str,
    tab: &str,
    values: &Balances,
    at: i64,
) -> Result<Changes> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let updated = set_counts(&tx, league, tab, values, "manual", at)?;
    tx.commit()?;
    Ok(updated)
}
#[derive(Debug, Serialize)]
pub struct Accepted {
    pub batch: i64,
    pub league: String,
    pub tab: String,
    pub accepted: usize,
    pub added: Vec<i64>,
    pub existing: Vec<i64>,
    pub currency_changes: Changes,
}
pub fn accept(
    db: &mut Connection,
    league: &str,
    id: i64,
    only: Option<&[usize]>,
    at: i64,
) -> Result<Accepted> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let batch = review(&tx, league, id)?;
    let tab = &batch.tab;
    let indices = only.map_or_else(
        || (1..=batch.entries.len()).collect::<Vec<_>>(),
        |s| s.to_vec(),
    );
    let mut seen = BTreeSet::new();
    ensure!(
        !indices.is_empty()
            && indices
                .iter()
                .all(|i| (1..=batch.entries.len()).contains(i) && seen.insert(i)),
        "Select distinct one-based indices in this batch"
    );
    let mut values = Balances::new();
    let mut added = vec![];
    let mut existing = vec![];
    for &i in &indices {
        match &batch.entries[i - 1] {
            Entry::Currency { code, quantity } => {
                let n = quantity
                    .context("Unconfirmed count. Exclude it and set the tab total manually.")?;
                ensure!(
                    values.insert(code.clone(), n).is_none(),
                    "Multiple counts for one currency. Choose one with --only."
                );
            }
            Entry::Item { item, .. } => {
                let key = item::fingerprint(&item.raw);
                let found:Option<i64>=tx.query_row(
                    "SELECT id FROM owned WHERE league=? AND tab=? COLLATE STASH_CASE AND fingerprint=?",
                    params![league,tab,key],|r|r.get(0)).optional()?;
                if let Some(id) = found {
                    existing.push(id);
                    continue;
                }
                tx.execute("INSERT INTO owned(league,tab,fingerprint,raw,stamp,source) VALUES(?,?,?,?,?,?)",
                    params![league,tab,key,item.raw,batch.observed,batch.source])?;
                added.push(tx.last_insert_rowid());
            }
        }
    }
    let changes = set_counts(&tx, league, tab, &values, &batch.source, at)?;
    discard(&tx, league, id)?;
    tx.commit()?;
    Ok(Accepted {
        batch: id,
        league: league.into(),
        tab: batch.tab,
        accepted: indices.len(),
        added,
        existing,
        currency_changes: changes,
    })
}
#[derive(Clone, Debug, Serialize)]
pub struct Count {
    pub id: i64,
    pub tab: String,
    pub code: String,
    pub quantity: u64,
    pub observed: String,
    pub source: String,
}
#[derive(Debug, Serialize)]
pub struct Wallet {
    pub league: String,
    pub balances: Balances,
    pub records: Vec<Count>,
    pub changes: Changes,
}
pub fn wallet(db: &Connection, league: &str, tab: Option<&str>, history: bool) -> Result<Wallet> {
    if let Some(t) = tab {
        check_tab(league, t)?;
    }
    let mut stmt=db.prepare(
        "SELECT id,tab,code,quantity,observed,source FROM currency_log WHERE league=?1 AND (?2 IS NULL OR tab=?2 COLLATE STASH_CASE) ORDER BY id DESC")?;
    let mut rows = stmt.query(params![trade::league(league)?, tab])?;
    let mut seen = BTreeSet::new();
    let mut balances = Balances::new();
    let mut records = vec![];
    while let Some(row) = rows.next()? {
        let tab: String = row.get(1)?;
        let code: String = row.get(2)?;
        let quantity = u64::try_from(row.get::<_, i64>(3)?)?;
        if seen.insert((caseless::default_case_fold_str(&tab), code.clone())) {
            let total = balances.entry(code.clone()).or_default();
            *total = total
                .checked_add(quantity)
                .context("Total exceeds supported range")?;
        } else if !history {
            continue;
        }
        records.push(Count {
            id: row.get(0)?,
            tab,
            code,
            quantity,
            observed: storage::timestamp(row.get(4)?),
            source: row.get(5)?,
        });
    }
    Ok(Wallet {
        league: league.into(),
        balances,
        records,
        changes: Changes::new(),
    })
}
#[derive(Clone, Debug)]
pub struct Owned {
    pub id: i64,
    pub tab: String,
    pub observed: i64,
    pub source: String,
    pub item: Item,
}
pub fn owned(db: &Connection, league: &str, tab: Option<&str>) -> Result<Vec<Owned>> {
    if let Some(t) = tab {
        check_tab(league, t)?;
    }
    let mut stmt=db.prepare(
        "SELECT id,tab,stamp,source,raw FROM owned WHERE league=?1 AND (?2 IS NULL OR tab=?2 COLLATE STASH_CASE) ORDER BY id")?;
    let mut rows = stmt.query(params![trade::league(league)?, tab])?;
    let mut items = vec![];
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        let item = Item::parse(&row.get::<_, String>(4)?)
            .with_context(|| format!("Review invalid stash item {id}"))?;
        items.push(Owned {
            id,
            tab: row.get(1)?,
            observed: row.get(2)?,
            source: row.get(3)?,
            item,
        });
    }
    Ok(items)
}
pub struct Details<'a> {
    pub raw: bool,
    pub scores: bool,
    pub at: i64,
    pub catalog: Option<&'a Connection>,
}
pub fn list(
    db: &Connection,
    league: &str,
    tab: Option<&str>,
    query: &str,
    details: Details<'_>,
) -> Result<Value> {
    let Details {
        raw,
        scores,
        at,
        catalog,
    } = details;
    let rules = scores.then(|| storage::rules(db)).transpose()?;
    let mut items = vec![];
    let needle = query.to_lowercase();
    for entry in owned(db, league, tab)? {
        let item = entry.item;
        if !item.raw.to_lowercase().contains(&needle) {
            continue;
        }
        let mut row = json!({"id":entry.id,"tab":entry.tab,"observed":storage::timestamp(entry.observed),
            "source":entry.source,"slots":item::slots(&item.kind),"name":item.name,"base":item.base,"rarity":item.rarity,
            "item_level":item.item_level,"stats":item.stats,"restricted":item.restricted});
        if raw {
            row["raw"] = json!(item.raw)
        }
        if let Some(rules) = &rules {
            let grade = score::grade(&item, rules);
            row["crafting"] = json!(crate::craft::assess(&item, catalog, &grade, rules, None)?);
            row["substats"] = json!(grade);
            if let Some(salvage) = item.salvage_info() {
                row["salvage"] = json!(salvage);
            }
            if item.rarity == "Unique" {
                row["market"] = json!(price::quote_unique(db, league, &item, at)?)
            }
        }
        items.push(row);
    }
    let mut stmt = db.prepare(
        "SELECT id,tab,source,observed,json_array_length(entries) FROM batches WHERE league=?1
        AND state='pending' AND (?2 IS NULL OR tab=?2 COLLATE STASH_CASE) ORDER BY id",
    )?;
    let mut rows = stmt.query(params![league, tab])?;
    let mut batches = vec![];
    while let Some(r) = rows.next()? {
        batches.push(json!({"batch":r.get::<_,i64>(0)?,"tab":r.get::<_,String>(1)?,"source":r.get::<_,String>(2)?,
            "created":storage::timestamp(r.get(3)?),"count":r.get::<_,i64>(4)?}))
    }
    Ok(json!({"league":league,"items":items,"batches":batches}))
}
