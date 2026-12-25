//! Deduplicate before expanding eligible slots. A receipt, an old socket
//! version and a second observation in another tab cannot create more copies.
use crate::{
    build::Layout,
    gear,
    item::{self, Item},
    money::Amounts,
    plans::{Plan, budget::Budget},
    price, purchases, score,
    snapshots::Snapshot,
    stash, storage,
};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: String,
    pub slots: Vec<String>,
    pub item: Item,
    pub key: String,
    pub price: Amounts,
}
impl Candidate {
    pub fn owned(&self) -> bool {
        self.price.is_empty()
    }
}
pub struct Inventory {
    pub entries: Vec<Candidate>,
    pub unavailable: BTreeMap<String, String>,
    pub unpriced: Vec<String>,
    pub info: Value,
}
pub fn owned(
    db: &Connection,
    s: &Snapshot,
    layout: &Layout,
    slots: &[String],
    at: i64,
) -> Result<(Vec<Candidate>, Value)> {
    let mut seen = layout
        .gear
        .values()
        .chain(layout.jewels.values())
        .map(|r| item::fingerprint(r))
        .collect::<BTreeSet<_>>();
    seen.extend(purchases::obsolete(db, s)?.into_keys());
    let mut rows = vec![];
    for r in purchases::receipts(db, s, at)? {
        if r.status == purchases::Status::Available {
            let current = r.item.id();
            seen.extend(r.aliases.into_iter().filter(|k| *k != current));
            rows.push((
                format!("purchase:{}", r.purchase_id),
                r.item,
                None,
                r.recorded_at,
            ));
        } else {
            seen.extend(r.aliases);
        }
    }
    for entry in stash::owned(db, &s.league, None)? {
        rows.push((
            format!("stash:{}", entry.id),
            entry.item,
            Some(entry.tab),
            storage::timestamp(entry.observed),
        ));
    }
    let mut entries = vec![];
    let mut summary = json!({});
    for (id, item, tab, observed) in rows {
        let fits = gear::positions(&item, layout);
        let slots = slots
            .iter()
            .filter(|slot| fits.contains(slot))
            .cloned()
            .collect::<Vec<_>>();
        let key = item.id();
        if slots.is_empty() || item.requirements.level > layout.level || !seen.insert(key.clone()) {
            continue;
        }
        summary[&id] = json!({"name":item.name,"tab":tab,"observed_at":observed,"slots":slots});
        entries.push(Candidate {
            id,
            slots,
            item,
            key,
            price: Amounts::new(),
        });
    }
    Ok((entries, summary))
}
pub fn collect(
    db: &Connection,
    s: &Snapshot,
    layout: &Layout,
    plan: &Plan,
    budget: &Budget,
    at: i64,
) -> Result<Inventory> {
    let mut unavailable = BTreeMap::new();
    let mut future = json!({});
    let (mut entries, owned) = owned(db, s, layout, &plan.slots, at)?;
    let blocked = layout
        .gear
        .values()
        .chain(layout.jewels.values())
        .map(|r| item::fingerprint(r))
        .chain(purchases::obsolete(db, s)?.into_keys())
        .chain(entries.iter().map(|e| e.key.clone()))
        .collect::<BTreeSet<_>>();
    let mut prices = json!({});
    let mut observed = json!({});
    let mut unpriced = vec![];
    let mut undated = vec![];
    let mut stale = vec![];
    let mut missing = vec![];
    let mut unknown = json!({});
    let mut grades = json!({});
    let mut market = json!({});
    let rules = storage::rules(db)?;
    let linked = plan.requires_link();
    for offer in &plan.listings {
        let id = &offer.id;
        let item = Item::parse(&offer.item)?;
        let key = item.id();
        let required = item.requirements.level;
        let fits = gear::positions(&item, layout);
        let slots = offer
            .slots
            .iter()
            .filter(|n| fits.contains(n) && plan.slots.contains(n))
            .cloned()
            .collect::<Vec<_>>();
        if offer.observed().is_none() {
            undated.push(id);
        }
        observed[id] = json!(offer.observed_at);
        if offer.stale(at) {
            stale.push(id);
        }
        if let Some(ask) = &offer.price {
            prices[id] = json!(ask)
        } else {
            unpriced.push(id.clone());
        }
        if let Some(reason) = offer.issue(&s.league, linked) {
            unavailable.insert(id.clone(), reason);
            continue;
        }
        if required > layout.level {
            let cost = offer.price.as_ref().map(|ask| budget.check(ask));
            let (amount, reason) = match cost {
                Some(Ok(c)) => (Some(c.cost), None),
                Some(Err(e)) => (None, Some(e.reason)),
                None => (None, Some("missing asking price")),
            };
            future[id] = json!({"name":item.name,"slots":slots,"required_level":required,"levels_needed":required-layout.level,
                "within_target":plan.assisted.future_level.map(|n|required<=n),"price":offer.price,"observed_at":offer.observed_at,
                "time_unknown":offer.observed().is_none(),"stale":offer.stale(at),"budget_error":reason,"cost":amount,"verified":false});
            unavailable.insert(id.clone(), format!("Requires level {required}"));
            continue;
        }
        let Some(ask) = &offer.price else {
            unavailable.insert(id.clone(), "Missing asking price".into());
            continue;
        };
        if blocked.contains(&key) {
            unavailable.insert(
                id.clone(),
                "Equipped, owned or superseded copy. Verify a separate item.".into(),
            );
            continue;
        }
        if slots.is_empty() || item.restricted("Unidentified") {
            unavailable.insert(
                id.clone(),
                "Unidentified or incompatible with the active equipment set".into(),
            );
            continue;
        }
        entries.push(Candidate {
            id: id.clone(),
            slots,
            item,
            key,
            price: ask.clone(),
        });
    }
    for e in &entries {
        let i = &e.item;
        if i.requirements.level == 0 {
            missing.push(e.id.clone());
        }
        grades[&e.id] = json!(score::grade(i, &rules));
        let other = i
            .rolls
            .iter()
            .filter(|r| r.values.is_none())
            .map(|r| &r.line)
            .collect::<Vec<_>>();
        if !other.is_empty() {
            unknown[&e.id] = json!(other);
        }
        if i.rarity == "Unique"
            && let Some(quote) = price::quote_unique(db, &s.league, i, at)?
        {
            market[&e.id] = json!(quote);
        }
    }
    let info = json!({"owned":owned,"market":market,"future_options":future,"unpriced":unpriced,
        "missing_level_text":missing,"unscored":unknown,"grades":grades,"listings":plan.listings.len(),
        "asking_prices":prices,"observed_at":observed,"undated_listings":undated,"stale_listings":stale});
    Ok(Inventory {
        entries,
        unavailable,
        unpriced,
        info,
    })
}
