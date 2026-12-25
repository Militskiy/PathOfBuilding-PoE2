//! Explicit receipts survive listing withdrawal. Observed asks, actual
//! payments, owned copies and confirmed wallet quantities are independent.
use crate::{
    build::Layout,
    gear,
    item::{self, Item},
    money::{self, Amounts},
    profiles, runes,
    snapshots::{Snapshot, edits},
    storage,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Available,
    Unavailable,
    Conflict,
    Equipped,
    Confirmed,
}
#[derive(Debug, Clone, Serialize)]
pub struct Receipt {
    pub purchase_id: i64,
    pub label: String,
    pub listing_id: String,
    pub name: String,
    pub slot: Option<String>,
    pub status: Status,
    pub ask: Amounts,
    pub paid: Amounts,
    pub observed_at: Option<String>,
    pub recorded_at: String,
    pub ask_stale: bool,
    #[serde(skip)]
    pub item: Item,
    #[serde(skip)]
    pub original: String,
    #[serde(skip)]
    pub aliases: BTreeSet<String>,
}
pub fn receipts(db: &Connection, s: &Snapshot, at: i64) -> Result<Vec<Receipt>> {
    let gear = Layout::from_xml(&s.current_xml()?)?;
    let equipped: BTreeMap<_, _> = gear
        .gear
        .iter()
        .chain(&gear.jewels)
        .map(|(slot, raw)| (item::fingerprint(raw), slot))
        .collect();
    let mut statement=db.prepare("SELECT id,label,listing_id,fingerprint,current_raw,ask,paid,observed,recorded,available FROM purchases WHERE league=? AND name=? ORDER BY id DESC")?;
    let mut prior = db.prepare("SELECT fingerprint FROM purchased_versions WHERE purchase=?")?;
    let mut records = statement.query(params![s.league, s.name])?;
    let mut out = vec![];
    while let Some(row) = records.next()? {
        let purchase_id: i64 = row.get(0)?;
        let item = Item::parse(&row.get::<_, String>(4)?)?;
        let original: String = row.get(3)?;
        let mut aliases = BTreeSet::from([original.clone(), item.id()]);
        aliases.extend(
            prior
                .query_map([purchase_id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
        let slot = s
            .reported
            .iter()
            .find(|(_, r)| r.receipt == Some(purchase_id))
            .map(|(k, _)| k)
            .or_else(|| aliases.iter().find_map(|k| equipped.get(k).copied()))
            .cloned();
        let status = if !row.get::<_, bool>(9)? {
            Status::Unavailable
        } else if let Some(slot) = &slot {
            if s.conflicts.contains(slot) {
                Status::Conflict
            } else if s.manual.contains_key(slot) {
                Status::Equipped
            } else {
                Status::Confirmed
            }
        } else {
            Status::Available
        };
        let observed: Option<i64> = row.get(7)?;
        out.push(Receipt {
            purchase_id,
            label: row.get(1)?,
            listing_id: row.get(2)?,
            item: item.clone(),
            original,
            aliases,
            name: item.name,
            slot,
            status,
            ask: serde_json::from_str(&row.get::<_, String>(5)?)?,
            paid: serde_json::from_str(&row.get::<_, String>(6)?)?,
            recorded_at: storage::timestamp(row.get(8)?),
            observed_at: observed.map(storage::timestamp),
            ask_stale: observed.is_none_or(|v| !(0..=86400).contains(&at.saturating_sub(v))),
        });
    }
    Ok(out)
}
pub fn obsolete(db: &Connection, s: &Snapshot) -> Result<BTreeMap<String, String>> {
    let mut q = db
        .prepare("SELECT fingerprint,replacement FROM socket_versions WHERE league=? AND name=?")?;
    Ok(
        q.query_map(params![s.league, s.name], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?,
    )
}
fn get(db: &Connection, s: &Snapshot, id: i64, at: i64) -> Result<Receipt> {
    receipts(db, s, at)?
        .into_iter()
        .find(|r| r.purchase_id == id)
        .context("No such receipt for this character and league")
}
pub fn ledger(
    db: &mut Connection,
    s: &Snapshot,
    update: Option<(i64, bool)>,
    at: i64,
) -> Result<Value> {
    let tx = db.transaction_with_behavior(if update.is_some() {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    })?;
    if let Some((id, available)) = update {
        check_revision(&tx, s)?;
        let before = get(&tx, s, id, at)?;
        ensure!(
            available || before.slot.is_none(),
            "This item is still equipped. Update the slot first."
        );
        if available == (before.status == Status::Unavailable) {
            tx.execute(
                "UPDATE purchases SET available=? WHERE league=? AND name=? AND id=?",
                params![available, s.league, s.name, id],
            )?;
            edits::record(
                &tx,
                &s.league,
                &s.name,
                at,
                "purchase availability",
                json!({"purchase_id":id,"available":available}),
            )?;
        }
    }
    let items = receipts(&tx, s, at)?;
    let mut total = Amounts::new();
    for row in &items {
        money::add(&mut total, &row.paid)?;
    }
    tx.commit()?;
    Ok(
        json!({"character":s.name,"league":s.league,"items":items,"total_paid":total,"balances_changed":false}),
    )
}
fn check_revision(db: &Connection, s: &Snapshot) -> Result<()> {
    ensure!(
        !db.is_autocommit()
            && db.query_row(
                "SELECT revision FROM builds WHERE league=? AND name=?",
                params![s.league, s.name],
                |r| r.get::<_, i64>(0)
            )? == s.revision,
        "This character changed. Refresh before recording a purchase or item change."
    );
    Ok(())
}
pub struct Sale<'a> {
    pub label: &'a str,
    pub listing: &'a str,
    pub raw: &'a str,
    pub ask: &'a Amounts,
    pub observed: Option<i64>,
    pub paid: &'a Amounts,
    pub equip: Option<&'a str>,
}
/// The plan is read by the caller inside the same immediate transaction.
pub fn record(db: &Connection, s: &Snapshot, sale: Sale<'_>, at: i64) -> Result<Value> {
    check_revision(db, s)?;
    money::validate(sale.ask, true)?;
    money::validate(sale.paid, true)?;
    let item = Item::parse(sale.raw)?;
    let key = item.id();
    let gear = Layout::from_xml(&s.current_xml()?)?;
    ensure!(
        item.item_level.is_some() && !gear::positions(&item, &gear).is_empty(),
        "Use a full identified equipment copy"
    );
    for r in receipts(db, s, at)? {
        if r.aliases.contains(&key) {
            ensure!(
                r.label == sale.label && r.listing_id == sale.listing,
                "Indistinguishable item already recorded"
            );
        }
    }
    let inserted=db.execute("INSERT INTO purchases(league,name,label,listing_id,fingerprint,raw,current_raw,ask,paid,observed,recorded)
        VALUES(?1,?2,?3,?4,?5,?6,?6,?7,?8,?9,?10) ON CONFLICT DO NOTHING",
        params![s.league,s.name,sale.label,sale.listing,key,item.raw,serde_json::to_string(sale.ask)?,serde_json::to_string(sale.paid)?,sale.observed,at])?==1;
    let id: i64 = db
        .query_row(
            "SELECT id FROM purchases WHERE league=? AND name=? AND label=? AND listing_id=?",
            params![s.league, s.name, sale.label, sale.listing],
            |r| r.get(0),
        )
        .optional()?
        .context("A receipt for this item already exists")?;
    let previous = get(db, s, id, at)?;
    ensure!(
        previous.original == key && previous.paid == *sale.paid,
        "Conflicting item or payment for this listing"
    );
    if inserted {
        db.execute(
            "INSERT INTO purchased_versions(purchase,fingerprint) VALUES(?,?)",
            params![id, key],
        )?;
        edits::record(
            db,
            &s.league,
            &s.name,
            at,
            "purchase",
            json!({"purchase_id":id,"paid":sale.paid,"label":sale.label,"listing_id":sale.listing}),
        )?;
    }
    let saved = if let Some(slot) = sale.equip {
        equip_in(db, s, Some(slot), Select::Purchase(id), at)?.0
    } else {
        s.clone()
    };
    let mut result = json!(get(db, &saved, id, at)?);
    result["recorded"] = json!(inserted);
    result["balances_changed"] = json!(false);
    Ok(result)
}
pub enum Select<'a> {
    Manual(&'a str),
    Loot(i64),
    Purchase(i64),
    Empty,
    Import,
}
pub fn equip(
    db: &mut Connection,
    s: &Snapshot,
    slot: Option<&str>,
    selection: Select<'_>,
    at: i64,
) -> Result<Value> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (out, slot) = equip_in(&tx, s, slot, selection, at)?;
    let mut result = profiles::result(&out)?;
    result["slot"] = json!(slot);
    result["purchase_id"] = json!(out.reported.get(&slot).and_then(|r| r.receipt));
    result["balances_changed"] = json!(false);
    tx.commit()?;
    Ok(result)
}
fn equip_in(
    db: &Connection,
    s: &Snapshot,
    slot: Option<&str>,
    selection: Select<'_>,
    at: i64,
) -> Result<(Snapshot, String)> {
    check_revision(db, s)?;
    let layout = Layout::from_xml(&s.current_xml()?)?;
    let (item, source, mut receipt) = match selection {
        Select::Manual(raw) => (Some(Item::parse(raw)?), "manual", None),
        Select::Loot(id) => {
            let drop = crate::loot::history::get(db, &s.league, &s.name, id, true)?;
            (Some(*drop.item.context("No full item copy")?), "loot", None)
        }
        Select::Purchase(id) => {
            let r = get(db, s, id, at)?;
            ensure!(
                !matches!(r.status, Status::Unavailable | Status::Conflict),
                "This purchase is unavailable or conflicts with equipped gear"
            );
            (Some(r.item), "purchase", Some(id))
        }
        Select::Empty => (None, "manual", None),
        Select::Import => (None, "import", None),
    };
    let slot = if let Some(i) = &item {
        let slots = gear::positions(i, &layout);
        let slot = slot
            .map(str::to_owned)
            .or_else(|| match slots.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            })
            .context("Choose a compatible active slot explicitly")?;
        ensure!(
            slots.contains(&slot),
            "The item does not fit this active slot"
        );
        ensure!(
            i.requirements.level <= layout.level,
            "Requires level {}",
            i.requirements.level
        );
        let id = i.id();
        if source != "manual" {
            ensure!(
                !obsolete(db, s)?.contains_key(&id),
                "An older socket layout cannot be re-equipped"
            );
        }
        for r in receipts(db, s, at)? {
            if r.aliases.contains(&id) {
                ensure!(
                    r.status != Status::Unavailable && r.item.id() == id,
                    "This receipt is unavailable or has a newer socket layout"
                );
                ensure!(
                    r.slot.as_ref().is_none_or(|other| *other == slot),
                    "This receipt is already equipped in another slot"
                );
                receipt = Some(r.purchase_id);
            }
        }
        slot
    } else {
        slot.context("Choose an equipment slot")?.to_owned()
    };
    let replacement = (source != "import").then(|| item.as_ref().map(|i| i.raw.as_str()));
    let updated = edits::apply(
        db,
        s,
        edits::Edit {
            slot: &slot,
            replacement,
            source,
            receipt,
        },
        at,
    )?;
    Ok((updated, slot))
}

pub fn rune(
    db: &mut Connection,
    s: &Snapshot,
    slot: &str,
    change: runes::Change<'_>,
    book: &runes::Book,
    at: i64,
) -> Result<Value> {
    let layout = Layout::from_xml(&s.current_xml()?)?;
    ensure!(
        profiles::active(slot, &layout) && !s.conflicts.iter().any(|k| k == slot),
        "Choose an active slot and resolve any gear conflict first"
    );
    let item = Item::parse(
        layout
            .slot(slot)
            .context("Select an equipped item with its full text")?,
    )?;
    let (updated, info) = change.render(book, &item, &runes::kind(&item, slot), layout.level)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_revision(&tx, s)?;
    let (prior, current) = (item.id(), updated.id());
    let mut out = s.clone();
    if prior != current {
        let history = receipts(&tx, s, at)?;
        let receipt = history
            .iter()
            .find(|r| r.slot.as_deref() == Some(slot) && r.status != Status::Unavailable)
            .map(|r| r.purchase_id);
        ensure!(
            history
                .iter()
                .all(|r| Some(r.purchase_id) == receipt || !r.aliases.contains(&current)),
            "New socket layout matches another purchase"
        );
        tx.execute("INSERT INTO socket_versions(league,name,fingerprint,replacement,stamp) VALUES(?,?,?,?,?)
            ON CONFLICT(league,name,fingerprint) DO UPDATE SET replacement=excluded.replacement,stamp=excluded.stamp",params![s.league,s.name,prior,current,at])?;
        tx.execute(
            "UPDATE socket_versions SET replacement=? WHERE league=? AND name=? AND replacement=?",
            params![current, s.league, s.name, prior],
        )?;
        tx.execute(
            "DELETE FROM socket_versions WHERE league=? AND name=? AND fingerprint=?",
            params![s.league, s.name, current],
        )?;
        if let Some(id) = receipt {
            tx.execute(
                "UPDATE purchases SET current_raw=? WHERE id=? AND name=? AND league=?",
                params![updated.raw, id, s.name, s.league],
            )?;
            for key in [&prior, &current] {
                tx.execute(
                    "INSERT OR IGNORE INTO purchased_versions(purchase,fingerprint) VALUES(?,?)",
                    params![id, key],
                )?;
            }
        }
        out = edits::apply(
            &tx,
            s,
            edits::Edit {
                slot,
                replacement: Some(Some(&updated.raw)),
                source: "rune",
                receipt,
            },
            at,
        )?;
    }
    tx.commit()?;
    let mut result = profiles::result(&out)?;
    result
        .as_object_mut()
        .unwrap()
        .extend(info.as_object().unwrap().clone());
    result["slot"] = json!(slot);
    Ok(result)
}
pub fn loot_id(db: &Connection, s: &Snapshot, name: &str) -> Result<i64> {
    let ids=db.prepare("SELECT id FROM drops WHERE league=? AND (owner=? OR owner='') AND name=? COLLATE NOCASE LIMIT 2")?
        .query_map(params![s.league,s.name,name],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let [id] = ids.as_slice() else {
        anyhow::bail!("Choose an exact, unambiguous loot ID")
    };
    Ok(*id)
}
