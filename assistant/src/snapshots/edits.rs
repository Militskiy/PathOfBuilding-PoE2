//! Player reports are overlays, scoped to the selected gear set. Matching saves
//! confirm them without losing the observation if a later save rolls back.
use super::{Body, Origin, Snapshot};
use crate::{
    build::Layout,
    item::{self, Item},
    storage,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub raw: Option<String>,
    pub previous: Option<String>,
    pub source: String,
    pub reported: i64,
    pub confirmed: Option<i64>,
    pub receipt: Option<i64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Level {
    pub level: u32,
    pub reported: i64,
    pub confirmed: Option<i64>,
    pub conflict: bool,
}

fn eq(a: Option<&String>, b: Option<&String>) -> bool {
    a.map(|s| item::fingerprint(s)) == b.map(|s| item::fingerprint(s))
}
fn reports(
    db: &Connection,
    league: &str,
    name: &str,
    set: &str,
) -> Result<BTreeMap<String, Report>> {
    let mut q=db.prepare("SELECT slot,raw,previous,source,reported,confirmed,receipt FROM manual_items WHERE league=? AND name=? AND item_set IN ('',?) ORDER BY item_set,slot")?;
    let rows = q.query_map(params![league, name, set], |r| {
        Ok((
            r.get(0)?,
            Report {
                raw: r.get(1)?,
                previous: r.get(2)?,
                source: r.get(3)?,
                reported: r.get(4)?,
                confirmed: r.get(5)?,
                receipt: r.get(6)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn load(db: &Connection, mut s: Snapshot) -> Result<Snapshot> {
    let layout = Layout::from_xml(&s.body.xml)?;
    s.reported = reports(db, &s.league, &s.name, &layout.item_set)?;
    s.level_report = db
        .query_row(
            "SELECT level,reported,confirmed,conflict FROM level_reports WHERE league=? AND name=?",
            params![s.league, s.name],
            |r| {
                Ok(Level {
                    level: r.get(0)?,
                    reported: r.get(1)?,
                    confirmed: r.get(2)?,
                    conflict: r.get(3)?,
                })
            },
        )
        .optional()?;
    for (slot, r) in &s.reported {
        let current = layout.slot(slot);
        if eq(r.raw.as_ref(), current) {
            continue;
        }
        let mut conflict = r.confirmed.is_some() || !eq(r.previous.as_ref(), current);
        if slot.starts_with("Jewel ") && !layout.jewel_slots.contains(slot) {
            s.conflicts.push(slot.clone());
            continue;
        }
        s.manual.insert(slot.clone(), r.raw.clone());
        if let Some(raw) = &r.raw {
            for (other, text) in layout.gear.iter().chain(&layout.jewels) {
                if other != slot && !s.reported.contains_key(other) && eq(Some(raw), Some(text)) {
                    s.duplicate_slots.insert(other.clone(), slot.clone());
                    // Never simulate both a moved item and its replacement.
                    s.manual.insert(other.clone(), None);
                    conflict = true;
                }
            }
        }
        if conflict {
            s.conflicts.push(slot.clone());
        }
    }
    Ok(s)
}
fn clear_undo_reports(db: &Connection, l: &str, n: &str) -> Result<()> {
    db.execute("DELETE FROM undo_levels WHERE league=? AND name=?", [l, n])?;
    db.execute(
        "DELETE FROM undo_confirmations WHERE league=? AND name=?",
        [l, n],
    )?;
    Ok(())
}
pub(super) fn undo_reports(db: &Connection, l: &str, n: &str, body: &Body) -> Result<()> {
    // Preserve later corrections, even if they lower the level. An Undo is
    // not a new account observation that could confirm or retire a report.
    let gear = Layout::from_xml(&body.xml)?;
    db.execute(
        "UPDATE level_reports SET conflict=level!=? WHERE league=? AND name=?",
        params![gear.level, l, n],
    )?;
    db.execute("INSERT INTO level_reports(league,name,level,reported,confirmed,conflict)
        SELECT league,name,level,reported,confirmed,conflict FROM undo_levels WHERE league=? AND name=?
        ON CONFLICT(league,name) DO UPDATE SET level=excluded.level,reported=excluded.reported,
            confirmed=excluded.confirmed,conflict=excluded.conflict",[l,n])?;
    db.execute("UPDATE manual_items AS m SET confirmed=u.confirmed FROM undo_confirmations AS u
        WHERE u.league=? AND u.name=? AND m.league=u.league AND m.name=u.name AND m.item_set=u.item_set AND m.slot=u.slot",[l,n])?;
    clear_undo_reports(db, l, n)
}
pub(super) fn reconcile(
    db: &Connection,
    league: &str,
    name: &str,
    body: &Body,
    at: i64,
) -> Result<()> {
    let gear = Layout::from_xml(&body.xml)?;
    attach_legacy(db, league, name, &gear.item_set)?;
    clear_undo_reports(db, league, name)?;
    db.execute(
        "INSERT INTO undo_levels SELECT league,name,level,reported,confirmed,conflict
        FROM level_reports WHERE league=? AND name=?",
        [league, name],
    )?;
    db.execute(
        "INSERT INTO undo_confirmations SELECT league,name,item_set,slot,confirmed
        FROM manual_items WHERE league=? AND name=? AND item_set=?",
        params![league, name, gear.item_set],
    )?;
    for (slot, r) in reports(db, league, name, &gear.item_set)? {
        if eq(r.raw.as_ref(), gear.slot(&slot)) {
            db.execute("UPDATE manual_items SET confirmed=? WHERE league=? AND name=? AND item_set=? AND slot=?",
                params![at,league,name,gear.item_set,slot])?;
        }
    }
    if matches!(body.origin, Origin::Official | Origin::Synthetic) {
        db.execute(
            "DELETE FROM level_reports WHERE league=? AND name=? AND level<=?",
            params![league, name, gear.level],
        )?;
    }
    db.execute("UPDATE level_reports SET conflict=level!=?1,confirmed=CASE WHEN level=?1 THEN ?2 ELSE confirmed END WHERE league=?3 AND name=?4",
        params![gear.level,at,league,name])?;
    Ok(())
}
pub fn attach_legacy(db: &Connection, league: &str, name: &str, set: &str) -> Result<()> {
    db.execute(
        "UPDATE manual_items SET item_set=? WHERE league=? AND name=? AND item_set=''",
        params![set, league, name],
    )?;
    Ok(())
}
pub fn record(
    db: &Connection,
    league: &str,
    name: &str,
    at: i64,
    event: &str,
    changes: Value,
) -> Result<()> {
    db.execute(
        "INSERT INTO journal(league,name,stamp,event,changes) VALUES(?,?,?,?,?)",
        params![league, name, at, event, changes.to_string()],
    )?;
    Ok(())
}
pub(super) fn log_import(
    db: &Connection,
    league: &str,
    name: &str,
    old: Option<&Snapshot>,
    body: &Body,
    at: i64,
) -> Result<()> {
    let prev = old.map(|s| Layout::from_xml(&s.body.xml)).transpose()?;
    let next = Layout::from_xml(&body.xml)?;
    let mut changes = json!({"source":body.origin.label(),"set":next.item_set});
    if prev.as_ref().map(|p| p.level) != Some(next.level) {
        changes["level"] = json!([prev.as_ref().map(|p| p.level), next.level]);
    }
    let mut slots = next.gear.keys().collect::<BTreeSet<_>>();
    if let Some(p) = &prev {
        slots.extend(p.gear.keys());
    }
    for slot in slots {
        let before = prev.as_ref().and_then(|p| p.slot(slot));
        let after = next.slot(slot);
        if !eq(before, after) {
            changes[slot] = json!([title(before), title(after)]);
        }
    }
    record(
        db,
        league,
        name,
        at,
        if old.is_some() {
            "sync"
        } else {
            "first import"
        },
        changes,
    )
}
pub fn history(db: &Connection, s: &Snapshot) -> Result<Vec<Value>> {
    let mut q = db.prepare(
        "SELECT seq,stamp,event,changes FROM journal WHERE league=? AND name=? ORDER BY seq DESC",
    )?;
    let mut rows = q.query(params![s.league, s.name])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let changes: Value = serde_json::from_str(&r.get::<_, String>(3)?)?;
        out.push(json!({"seq":r.get::<_,i64>(0)?,"time":storage::timestamp(r.get(1)?),"event":r.get::<_,String>(2)?,"changes":changes}));
    }
    Ok(out)
}
pub fn bump(db: &Connection, s: &Snapshot) -> Result<()> {
    ensure!(
        db.execute(
            "UPDATE builds SET revision=revision+1,
             undo=CASE WHEN revision=1 THEN NULL ELSE undo END,
             undo_at=CASE WHEN revision=1 THEN NULL ELSE undo_at END WHERE league=? AND name=? AND revision=?",
            params![s.league, s.name, s.revision]
        )? == 1,
        "The saved character changed during this edit"
    );
    Ok(())
}
pub fn level(db: &mut Connection, s: &Snapshot, value: Option<u32>, at: i64) -> Result<Snapshot> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let old = s.summary()?.level;
    let imported = Layout::from_xml(&s.body.xml)?.level;
    if let Some(n) = value {
        ensure!(
            (1..=100).contains(&n),
            "The reported level must be from 1 to 100"
        );
        if s.level_report
            .as_ref()
            .is_some_and(|r| r.level == n && !r.conflict)
        {
            return super::require(&tx, &s.league, &s.name);
        }
        bump(&tx, s)?;
        tx.execute("INSERT INTO level_reports(league,name,level,reported,conflict) VALUES(?,?,?,?,0) ON CONFLICT(league,name) DO UPDATE SET level=excluded.level,reported=excluded.reported,confirmed=NULL,conflict=0",
            params![s.league,s.name,n,at])?;
    } else {
        ensure!(s.body.origin != Origin::Manual, "No import to restore");
        if s.level_report.is_none() {
            return super::require(&tx, &s.league, &s.name);
        }
        bump(&tx, s)?;
        tx.execute(
            "DELETE FROM level_reports WHERE league=? AND name=?",
            params![s.league, s.name],
        )?;
    }
    tx.execute(
        "DELETE FROM undo_levels WHERE league=? AND name=?",
        params![s.league, s.name],
    )?;
    record(
        &tx,
        &s.league,
        &s.name,
        at,
        "level update",
        json!({"level":[old,value.unwrap_or(imported)]}),
    )?;
    let result = super::require(&tx, &s.league, &s.name)?;
    tx.commit()?;
    Ok(result)
}
fn title(raw: Option<&String>) -> Option<String> {
    raw.and_then(|r| Item::parse(r).ok()).map(|i| i.name)
}
pub struct Edit<'a> {
    pub slot: &'a str,
    pub replacement: Option<Option<&'a str>>,
    pub source: &'a str,
    pub receipt: Option<i64>,
}
/// The caller owns an immediate transaction so a purchase and an equipment
/// change either both succeed or both roll back.
pub fn apply(db: &Connection, s: &Snapshot, change: Edit<'_>, at: i64) -> Result<Snapshot> {
    let Edit {
        slot,
        replacement,
        source,
        receipt,
    } = change;
    ensure!(
        !db.is_autocommit(),
        "Equipment edits require an active transaction"
    );
    let gear = Layout::from_xml(&s.body.xml)?;
    let active = Layout::from_xml(&s.current_xml()?)?;
    ensure!(
        !slot.trim().is_empty() && slot.len() <= 100 && !slot.chars().any(char::is_control),
        "Invalid slot"
    );
    let key = (&s.league, &s.name);
    let prior = s.reported.get(slot);
    if let Some(raw) = replacement {
        if let Some(text) = raw {
            let item = Item::parse(text)?;
            ensure!(
                crate::gear::positions(&item, &gear)
                    .iter()
                    .any(|p| p == slot)
                    || (item.kind.is_empty() && gear.slot(slot).is_some() && source == "rune"),
                "This item does not fit the active slot"
            );
            ensure!(
                !s.duplicate_slots.values().any(|s| s == slot)
                    && !active
                        .gear
                        .iter()
                        .chain(&active.jewels)
                        .any(|(other, v)| other != slot && item::fingerprint(v) == item.id()),
                "This copy already appears in another slot. Resolve the moved item first."
            );
            ensure!(text.len() <= 131072, "Item description too long");
        } else {
            ensure!(
                gear.slot(slot).is_some() || prior.is_some() || super::valid_slot(slot, &gear),
                "No such slot in the active set"
            );
        }
        if !s.conflicts.iter().any(|n| n == slot)
            && prior.is_some_and(|p| p.raw.as_deref() == raw && p.receipt == receipt)
        {
            return super::require(db, key.0, key.1);
        }
    } else {
        ensure!(s.body.origin != Origin::Manual, "No import to restore");
        if prior.is_none() {
            ensure!(
                super::valid_slot(slot, &gear) || gear.slot(slot).is_some(),
                "Unknown slot"
            );
            return super::require(db, key.0, key.1);
        }
    }
    bump(db, s)?;
    attach_legacy(db, key.0, key.1, &gear.item_set)?;
    db.execute(
        "DELETE FROM undo_confirmations WHERE league=? AND name=? AND item_set=? AND slot=?",
        params![key.0, key.1, gear.item_set, slot],
    )?;
    if let Some(raw) = replacement {
        db.execute("INSERT INTO manual_items(league,name,item_set,slot,raw,previous,reported,source,receipt) VALUES(?,?,?,?,?,?,?,?,?)
            ON CONFLICT(league,name,item_set,slot) DO UPDATE SET raw=excluded.raw,previous=excluded.previous,reported=excluded.reported,source=excluded.source,receipt=excluded.receipt,confirmed=NULL",
            params![key.0,key.1,gear.item_set,slot,raw,gear.slot(slot),at,source,receipt])?;
    } else {
        db.execute(
            "DELETE FROM manual_items WHERE league=? AND name=? AND item_set=? AND slot=?",
            params![key.0, key.1, gear.item_set, slot],
        )?;
    }
    let out = super::require(db, key.0, key.1)?;
    let after =
        Layout::from_xml(&out.current_xml()?).context("Cannot apply this equipment edit")?;
    record(
        db,
        key.0,
        key.1,
        at,
        if source == "rune" {
            "rune update"
        } else {
            "slot update"
        },
        json!({(slot):[title(active.slot(slot)),title(after.slot(slot))],"source":source,"purchase_id":receipt}),
    )?;
    Ok(out)
}
