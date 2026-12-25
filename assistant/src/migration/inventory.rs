use super::{Report, label, record, scrub, source_label, stamp, string, touch};
use crate::{
    input::{Entry, MAX_RECORDS},
    item::{self, Item},
    loot::{Action, Drop, history},
    money::{self, Amounts},
    plans::{self, Plan},
    score, snapshots, stash, storage, trade,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, Row, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn field(row: &Row<'_>, column: usize) -> Result<String> {
    Ok(row.get(column)?)
}
fn parse_item(r: &Row<'_>, hash: usize, raw: usize) -> Result<Item> {
    let i = Item::parse(&field(r, raw)?)?;
    ensure!(i.id() == field(r, hash)?, "Item fingerprint mismatch");
    Ok(i)
}
fn batch(encoded: &str) -> Result<Vec<Entry>> {
    let source: Vec<Value> = serde_json::from_str(encoded)?;
    ensure!(
        !source.is_empty() && source.len() <= MAX_RECORDS,
        "Invalid pending batch"
    );
    source
        .into_iter()
        .map(|r| {
            Ok(match string(&r, "kind")? {
                "currency" => {
                    let quantity: Option<u64> = serde_json::from_value(r["quantity"].clone())?;
                    ensure!(
                        quantity.is_none_or(|q| q <= 999_999_999_999),
                        "Invalid quantity"
                    );
                    Entry::Currency {
                        code: item::currency(string(&r, "code")?)?,
                        quantity,
                    }
                }
                "item" => Entry::Item {
                    item: Box::new(Item::parse(string(&r, "raw")?)?),
                    saved: None,
                },
                _ => bail!("Unknown pending entry"),
            })
        })
        .collect()
}
fn stash_rows(db: &Connection, tx: &Connection) -> Result<()> {
    let mut q =
        db.prepare("SELECT id,league,tab,source,created,entries FROM stash_batches ORDER BY id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let l = field(r, 1)?;
        let tab = field(r, 2)?;
        stash::check_tab(&l, &tab)?;
        let stamp = storage::parse_time(&field(r, 4)?)?;
        touch(tx, &l, stamp)?;
        let rows = batch(&field(r, 5)?)?;
        tx.execute("INSERT INTO batches(id,league,tab,source,observed,state,entries) VALUES(?,?,?,?,?,'pending',?)",
            params![r.get::<_,i64>(0)?,l,tab,source_label(&field(r,3)?),stamp,serde_json::to_string(&rows)?])?;
    }
    let mut q = db.prepare(
        "SELECT id,league,tab,source,observed,fingerprint,item,slots FROM stash_items ORDER BY id",
    )?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let l = field(r, 1)?;
        let tab = field(r, 2)?;
        stash::check_tab(&l, &tab)?;
        let stamp = storage::parse_time(&field(r, 4)?)?;
        touch(tx, &l, stamp)?;
        let item = parse_item(r, 5, 6)?;
        tx.execute(
            "INSERT INTO owned(id,league,tab,fingerprint,raw,stamp,source) VALUES(?,?,?,?,?,?,?)",
            params![
                id,
                l,
                tab,
                item.id(),
                item.raw,
                stamp,
                source_label(&field(r, 3)?)
            ],
        )?;
        let slots: Vec<String> = serde_json::from_str(&field(r, 7)?)?;
        record(tx, "owned_slots", &json!(id), json!(slots))?;
    }
    let mut q = db.prepare(
        "SELECT id,league,tab,code,quantity,observed,source FROM currency_log ORDER BY id",
    )?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let l = field(r, 1)?;
        let tab = field(r, 2)?;
        stash::check_tab(&l, &tab)?;
        let stamp = storage::parse_time(&field(r, 5)?)?;
        touch(tx, &l, stamp)?;
        tx.execute(
            "INSERT INTO currency_log VALUES(?,?,?,?,?,?,?)",
            params![
                r.get::<_, i64>(0)?,
                l,
                tab,
                item::currency(&field(r, 3)?)?,
                r.get::<_, i64>(4)?,
                stamp,
                source_label(&field(r, 6)?)
            ],
        )?;
    }
    Ok(())
}
fn drops(db: &Connection, tx: &Connection, report: &mut Report) -> Result<()> {
    let mut q = db
        .prepare("SELECT id,name,league,fingerprint,item,details FROM loot_versions ORDER BY id")?;
    let mut rows = q.query([])?;
    let rules = storage::rules(tx)?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let who = field(r, 1)?;
        let league = field(r, 2)?;
        if !who.is_empty() {
            snapshots::check_key(&league, &who)?
        }
        let item = parse_item(r, 3, 4)?;
        let mut data: Value = serde_json::from_str(&field(r, 5)?)?;
        // Sanitize once, before projecting into native history or backup.
        scrub(&mut data);
        let at = stamp(&data["observed"])?;
        touch(tx, &league, at)?;
        let action = match string(&data, "action")? {
            "save" | "keep" => Action::Keep,
            "review" => Action::Review,
            "disenchant" => Action::Disenchant,
            "vendor" => Action::Vendor,
            "sell" => Action::Sell,
            "hold" => Action::Hold,
            _ => bail!("Unknown recorded action"),
        };
        let substats = match serde_json::from_value(data["substats"].clone()) {
            Ok(grade) => grade,
            Err(_) => {
                report.warn("A legacy grade used an older shape. Preserved original evidence and restored known grade fields.");
                let mut grade = score::grade(&item, &rules);
                if let Some(points) = data["substats"]["points"].as_f64() {
                    grade.points = Some(points)
                }
                if let Some(band) = data["substats"]["band"].as_str() {
                    grade.band = band.into()
                }
                grade
            }
        };
        let d = Drop {
            owner: who.clone(),
            name: item.name.clone(),
            base: item.base.clone(),
            rarity: item.rarity.clone(),
            item_level: item.item_level,
            indices: vec![1],
            fingerprint: item.id(),
            loot_id: Some(id),
            possible_previous_ids: history::earlier(tx, &league, &who, &item, Some(id))?,
            substats,
            rule_id: string(&data, "rule_id")?.to_owned(),
            action,
            reason: string(&data, "reason")?.to_owned(),
            search: trade::filters::loot(&league, &item, true)?,
            observed: at,
            source: source_label(string(&data, "source")?).into(),
            preference: serde_json::from_value(data["preference"].clone())?,
            item: Some(Box::new(item)),
            ..Default::default()
        };
        tx.execute(
            "INSERT INTO drops VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            params![
                id,
                league,
                who,
                d.fingerprint,
                d.name,
                d.base,
                d.rarity,
                d.item_level,
                d.item.as_ref().unwrap().raw,
                at,
                serde_json::to_string(&d)?
            ],
        )?;
        record(tx, "loot_version", &json!(id), data)?;
    }
    let mut q =
        db.prepare("SELECT before_id,after_id,spent_ex,stamp FROM loot_spend ORDER BY rowid")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let a: i64 = r.get(0)?;
        let b: i64 = r.get(1)?;
        ensure!(tx.execute("INSERT INTO reported_costs SELECT ?1,?2,?3,?4 WHERE EXISTS(
          SELECT 1 FROM drops a JOIN drops b ON a.league=b.league AND a.owner=b.owner WHERE a.id=?1 AND b.id=?2)",
            params![a,b,r.get::<_,i64>(2)?,storage::parse_time(&field(r,3)?)?])?==1,"Cost refers to incompatible versions");
    }
    Ok(())
}
fn receipts(db: &Connection, tx: &Connection) -> Result<()> {
    let mut q=db.prepare("SELECT id,name,league,label,listing_id,fingerprint,item,ask,paid,observed,recorded,available,current_item FROM purchases ORDER BY id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (id, n, l) = (r.get::<_, i64>(0)?, field(r, 1)?, field(r, 2)?);
        let item = parse_item(r, 5, 6)?;
        let current = if let Some(raw) = r.get::<_, Option<String>>(12)? {
            Item::parse(&raw)?
        } else {
            item.clone()
        };
        let ask: Amounts = serde_json::from_str(&field(r, 7)?)?;
        let paid: Amounts = serde_json::from_str(&field(r, 8)?)?;
        money::validate(&ask, true)?;
        money::validate(&paid, true)?;
        let observed = r
            .get::<_, Option<String>>(9)?
            .filter(|s| !s.is_empty())
            .as_deref()
            .map(storage::parse_time)
            .transpose()?;
        tx.execute(
            "INSERT INTO purchases VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                id,
                l,
                n,
                label(&field(r, 3)?)?,
                label(&field(r, 4)?)?,
                item.id(),
                item.raw,
                current.raw,
                serde_json::to_string(&ask)?,
                serde_json::to_string(&paid)?,
                observed,
                storage::parse_time(&field(r, 10)?)?,
                r.get::<_, i64>(11)?
            ],
        )?;
        tx.execute("INSERT INTO purchased_versions SELECT fingerprint,?1 FROM socket_versions WHERE league=?2 AND name=?3 AND replacement=?4",params![id,l,n,current.id()])?;
    }
    super::undo::validate_receipts(tx)?;
    Ok(())
}
fn plans(db: &Connection, tx: &Connection, report: &mut Report) -> Result<()> {
    let mut q = db.prepare("SELECT name,league,label,payload FROM searches")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (n, l, label) = (field(r, 0)?, field(r, 1)?, field(r, 2)?);
        plans::token(&label)?;
        let s = snapshots::require(tx, &l, &n)?;
        let mut data: Value = serde_json::from_str(&field(r, 3)?)?;
        scrub(&mut data);
        let mut plan: Plan = serde_json::from_value(data).context("Unsupported saved plan")?;
        ensure!(plan.league == l, "Saved plan belongs to a different league");
        let mut ids = BTreeSet::new();
        let mut blocked = false;
        plan.requires_buyout_url = plan.requires_link();
        for entry in plan.listings.iter_mut().chain(&mut plan.withdrawn) {
            plans::check_id(&entry.id)?;
            ensure!(
                ids.insert(entry.id.clone()) && entry.league.as_ref().is_none_or(|v| v == &l),
                "Duplicate or cross-league listing"
            );
            let item = Item::parse(&entry.item)?;
            if let Some(price) = &entry.price {
                money::validate(price, true)?
            }
            if entry.rejected_status()
                || entry
                    .trade_url
                    .as_ref()
                    .is_some_and(|url| trade::links::matches_item(url, &l, &item).is_err())
            {
                entry.status = None;
                entry.trade_status = None;
                entry.trade_url = None;
                entry.instant_buyout = Some(false);
                blocked = true;
            }
            for prior in &mut entry.ask_history {
                if prior
                    .trade_url
                    .as_ref()
                    .is_some_and(|url| trade::links::matches_item(url, &l, &item).is_err())
                {
                    prior.trade_url = None;
                    blocked = true
                }
            }
        }
        plan.search_urls.retain(|url| {
            let ok = trade::buyout(url, &l).is_ok();
            blocked |= !ok;
            ok
        });
        for edit in plan.assisted.edits.values_mut() {
            for field in [&mut edit.url, &mut edit.future_url] {
                if field
                    .as_ref()
                    .is_some_and(|u| trade::buyout(u, &l).is_err())
                {
                    *field = None;
                    blocked = true
                }
            }
        }
        if blocked {
            report.warn("Invalid legacy search links were removed. Affected offers need a fresh Instant Buyout review.")
        }
        plan.validate_records(&s, i64::MAX, None)?;
        if plan.validate(&s, storage::now()).is_err() {
            report.warn("A saved plan has stale filters or equipment. Revalidate it against the current active set before reuse.");
        }
        tx.execute(
            "INSERT INTO searches VALUES(?,?,?,?,1,?)",
            params![l, n, label, serde_json::to_string(&plan)?, s.synced],
        )?;
    }
    Ok(())
}
pub(super) fn convert(db: &Connection, tx: &Connection, report: &mut Report) -> Result<()> {
    stash_rows(db, tx)?;
    drops(db, tx, report)?;
    receipts(db, tx)?;
    plans(db, tx, report)?;
    if db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name='sqlite_sequence'")?
        .exists([])?
    {
        for (old, new) in [
            ("stash_batches", "batches"),
            ("stash_items", "owned"),
            ("loot_versions", "drops"),
            ("currency_log", "currency_log"),
            ("purchases", "purchases"),
        ] {
            let last: i64 = db.query_row(
                "SELECT coalesce(max(seq),0) FROM sqlite_sequence WHERE name=?",
                [old],
                |r| r.get(0),
            )?;
            super::destination::sequence(tx, new, last)?;
        }
    }
    Ok(())
}
