//! First observations are immutable. Similar names are hints, never proof of a craft.
use super::Drop;
use crate::{
    input::{Batch, Entry, MAX_RECORDS},
    item::Item,
    trade,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub fn find(db: &Connection, name: &str, owner: &str, key: &str) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT id FROM drops WHERE league=? AND owner=? AND fingerprint=?")?
        .query_row(params![name, owner, key], |r| r.get(0))
        .optional()?)
}
pub(super) fn earlier(
    db: &Connection,
    name: &str,
    owner: &str,
    item: &Item,
    id: Option<i64>,
) -> Result<Vec<i64>> {
    if item.item_level.is_none() || !matches!(item.rarity.as_str(), "Rare" | "Unique") {
        return Ok(vec![]);
    }
    Ok(db.prepare_cached("SELECT id FROM drops WHERE league=? AND owner=? AND name=? AND base=? AND rarity=? AND item_level=? AND id<? ORDER BY id DESC LIMIT 3")?
        .query_map(params![name,owner,item.name,item.base,item.rarity,item.item_level,id.unwrap_or(i64::MAX)],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn insert(db: &Connection, name: &str, owner: &str, d: &Drop) -> Result<i64> {
    let item = d.item.as_ref().context("Expected item description")?;
    db.execute("INSERT INTO drops(league,owner,fingerprint,name,base,rarity,item_level,raw,observed,details)
        VALUES(?,?,?,?,?,?,?,?,?,?)",params![name,owner,d.fingerprint,d.name,d.base,d.rarity,d.item_level,item.raw,d.observed,serde_json::to_string(d)?])?;
    Ok(db.last_insert_rowid())
}
fn parse(id: i64, data: &str) -> Result<Drop> {
    let mut row: Drop = serde_json::from_str(data)?;
    row.loot_id = Some(id);
    Ok(row)
}
pub fn get(db: &Connection, name: &str, owner: &str, id: i64, shared: bool) -> Result<Drop> {
    let data: String = db
        .prepare_cached(
            "SELECT details FROM drops WHERE league=? AND (owner=? OR (owner='' AND ?)) AND id=?",
        )?
        .query_row(params![name, owner, shared, id], |r| r.get(0))
        .optional()?
        .context("No such drop for this character and league")?;
    parse(id, &data)
}
pub fn replay(db: &Connection, name: &str, owner: &str, ids: &[i64]) -> Result<Batch> {
    ensure!(ids.len() <= MAX_RECORDS, "Too many saved drops");
    let mut seen = BTreeSet::new();
    let mut batch = Batch::default();
    for &id in ids {
        if !seen.insert(id) {
            continue;
        }
        let record = get(db, name, owner, id, true)?;
        let saved = Some(crate::input::SavedId {
            owner: record.owner,
            id,
        });
        let mut item = record.item.context("Invalid saved drop")?;
        let variant = item.variant.clone();
        let base = item.base.clone();
        *item = Item::parse(&item.raw)?;
        item.variant = variant;
        item.base = base;
        batch.entries.push(Entry::Item { item, saved });
    }
    Ok(batch)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cost {
    pub before_id: i64,
    pub after_id: i64,
    pub spent_ex: i64,
    pub recorded_at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct History {
    pub character: Option<String>,
    pub league: String,
    pub items: Vec<Drop>,
    pub total_spent_ex: i64,
    pub crafts: Vec<Cost>,
}
pub fn list(db: &Connection, name: &str, owner: &str, query: &str, limit: u32) -> Result<History> {
    trade::league(name)?;
    ensure!(limit > 0, "Use a positive history limit");
    let query = query.to_lowercase();
    let mut stmt = db.prepare(
        "SELECT id,name,base,details FROM drops WHERE league=? AND owner=? ORDER BY id DESC",
    )?;
    let mut rows = stmt.query(params![name, owner])?;
    let mut items = vec![];
    let mut visible = BTreeSet::new();
    while let Some(row) = rows.next()? {
        if !query.is_empty()
            && !row.get::<_, String>(1)?.to_lowercase().contains(&query)
            && !row.get::<_, String>(2)?.to_lowercase().contains(&query)
        {
            continue;
        }
        let id = row.get(0)?;
        visible.insert(id);
        items.push(parse(id, &row.get::<_, String>(3)?)?);
        if items.len() == limit as usize {
            break;
        }
    }
    let costs=db.prepare("SELECT before_id,after_id,ex,stamp FROM reported_costs JOIN drops ON before_id=id WHERE league=? AND owner=? ORDER BY stamp DESC")?
        .query_map(params![name,owner],|r|Ok(Cost{before_id:r.get(0)?,after_id:r.get(1)?,spent_ex:r.get(2)?,recorded_at:r.get(3)?}))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let total_spent_ex = costs
        .iter()
        .map(|c| c.spent_ex)
        .try_fold(0i64, i64::checked_add)
        .context("Reported total too large")?;
    let crafts = costs
        .into_iter()
        .filter(|c| visible.contains(&c.before_id) || visible.contains(&c.after_id))
        .collect();
    Ok(History {
        character: (!owner.is_empty()).then(|| owner.into()),
        league: name.into(),
        items,
        total_spent_ex,
        crafts,
    })
}
pub fn forget(db: &Connection, name: &str, owner: &str, id: i64) -> Result<()> {
    let n = db
        .execute(
            "DELETE FROM drops WHERE league=? AND owner=? AND id=?",
            params![name, owner, id],
        )
        .context("Remove linked reports before deleting this version")?;
    ensure!(n == 1, "No matching drop");
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Comparison {
    pub before: Drop,
    pub after: Drop,
    pub spent_ex: Option<i64>,
    pub total_spent_ex: i64,
    pub points_delta: Option<f64>,
    pub rules_changed: bool,
    pub rolls_added: Vec<String>,
    pub rolls_removed: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spending {
    Show,
    Report(i64),
    Forget,
}
fn diff(a: &Item, b: &Item) -> Vec<String> {
    let mut seen = BTreeMap::<&str, usize>::new();
    for r in &b.rolls {
        *seen.entry(&r.line).or_default() += 1
    }
    let mut out = vec![];
    for r in &a.rolls {
        let n = seen.entry(&r.line).or_default();
        if *n > 0 {
            *n -= 1
        } else {
            out.push(r.line.clone())
        }
    }
    out
}
pub fn compare(
    db: &mut Connection,
    name: &str,
    owner: &str,
    ids: [i64; 2],
    spending: Spending,
    at: i64,
) -> Result<Comparison> {
    let [a, b] = ids;
    ensure!(a != b, "Choose two distinct versions");
    let tx = db.transaction_with_behavior(if spending == Spending::Show {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    })?;
    let before = get(&tx, name, owner, a, false)?;
    let after = get(&tx, name, owner, b, false)?;
    ensure!(
        before.name == after.name
            && before.base == after.base
            && before.rarity == after.rarity
            && before.item_level == after.item_level,
        "Versions must match in name, base, rarity and item level"
    );
    let old = before.item.as_ref().context("Missing first item")?;
    let new = after.item.as_ref().context("Missing second item")?;
    let rolls_added = diff(new, old);
    let rolls_removed = diff(old, new);
    let points_delta = before
        .substats
        .points
        .zip(after.substats.points)
        .map(|(x, y)| ((y - x) * 100.).round() / 100.);
    let rules_changed = before.rule_id != after.rule_id;
    match spending {
        Spending::Show => {}
        Spending::Forget => {
            ensure!(
                tx.execute(
                    "DELETE FROM reported_costs WHERE before_id=? AND after_id=?",
                    params![a, b]
                )? == 1,
                "No spending reported in this direction"
            );
        }
        Spending::Report(amount) => {
            ensure!(
                (0..=999_999_999_999).contains(&amount),
                "Invalid reported amount"
            );
            tx.execute(
                "INSERT INTO reported_costs VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
                params![a, b, amount, at],
            )?;
        }
    }
    let row:Option<(i64,i64)>=tx.query_row("SELECT before_id,ex FROM reported_costs WHERE min(before_id,after_id)=? AND max(before_id,after_id)=?",params![a.min(b),a.max(b)],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    if let Some((id, cost)) = row {
        ensure!(
            id == a,
            "Spending recorded in the opposite direction. Swap the IDs."
        );
        ensure!(
            !matches!(spending,Spending::Report(n) if n!=cost),
            "A different amount is already reported"
        );
    }
    let total_spent_ex=tx.query_row("SELECT coalesce(sum(ex),0) FROM reported_costs JOIN drops ON before_id=id WHERE league=? AND owner=?",params![name,owner],|r|r.get(0))?;
    tx.commit()?;
    Ok(Comparison {
        before,
        after,
        spent_ex: row.map(|p| p.1),
        total_spent_ex,
        points_delta,
        rules_changed,
        rolls_added,
        rolls_removed,
    })
}

/// Open a saved pair in the direction explicitly reported by the player.
pub fn direction(db: &Connection, ids: [i64; 2]) -> Result<[i64; 2]> {
    let [a, b] = ids;
    Ok(db.query_row("SELECT before_id,after_id FROM reported_costs WHERE min(before_id,after_id)=? AND max(before_id,after_id)=?",params![a.min(b),a.max(b)],|r|Ok([r.get(0)?,r.get(1)?])).optional()?.unwrap_or(ids))
}
