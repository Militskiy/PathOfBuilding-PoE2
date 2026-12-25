use super::{Ask, Offer, Plan, check_id, check_slots, validate_ask};
use crate::{
    gear,
    item::{self, Item},
    money::Amounts,
    purchases,
    snapshots::Snapshot,
    storage,
    trade::{self, links},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct Change {
    pub raw: Option<String>,
    pub price: Amounts,
    pub slots: Vec<String>,
    pub observed: i64,
    pub url: Option<String>,
    pub update: bool,
}
impl Plan {
    pub fn edit(
        &mut self,
        s: &Snapshot,
        id: &str,
        change: Option<Change>,
        at: i64,
    ) -> Result<Value> {
        check_id(id)?;
        let layout = check_slots(s, &self.slots)?;
        let mut next = self.clone();
        let pos = self.listings.iter().position(|e| e.id == id);
        let prior = pos.map(|i| &self.listings[i]);
        let require = self.requires_link();
        let (entry, status) = if let Some(delta) = change {
            ensure!(
                delta.update == prior.is_some() && !self.withdrawn.iter().any(|e| e.id == id),
                "Use --update for an active offer, or a new ID"
            );
            let raw = delta
                .raw
                .as_deref()
                .or_else(|| prior.map(|e| e.item.as_str()))
                .context("Supply a file for each new offer")?;
            let item = Item::parse(raw)?;
            ensure!(
                !item.restricted("Unidentified"),
                "Use a single identified item"
            );
            ensure!(
                item.requirements.level
                    <= layout
                        .level
                        .max(self.assisted.future_level.unwrap_or_default()),
                "Offer exceeds the future-level window"
            );
            let fits = gear::positions(&item, &layout);
            let choices = self
                .slots
                .iter()
                .filter(|n| fits.contains(n))
                .cloned()
                .collect::<Vec<_>>();
            let slots = if delta.slots.is_empty() {
                prior.map_or_else(|| choices.clone(), |e| e.slots.clone())
            } else {
                delta.slots
            };
            let mut used = BTreeSet::new();
            ensure!(
                !slots.is_empty() && slots.iter().all(|n| used.insert(n) && choices.contains(n)),
                "Choose distinct compatible slots in the selected plan"
            );
            let key = item.id();
            ensure!(
                !self
                    .listings
                    .iter()
                    .any(|e| e.id != id && item::fingerprint(&e.item) == key),
                "Already recorded this active item description"
            );
            validate_ask(&delta.price)?;
            ensure!(delta.observed <= at, "Offer time cannot be in the future");
            let url = delta
                .url
                .as_ref()
                .or_else(|| prior.and_then(|e| e.trade_url.as_ref()))
                .cloned();
            if let Some(u) = &url {
                links::matches_item(u, &s.league, &item)?;
                let k = trade::search_key(u, &s.league)?;
                if let Some(check) = self.market_checks.get(&k)
                    && check.matches == 0
                {
                    ensure!(
                        delta.observed > storage::parse_time(&check.observed_at)?,
                        "Recheck after the most recent empty result"
                    );
                    next.market_checks.remove(&k);
                }
            } else {
                ensure!(
                    !require,
                    "Supply the original Instant Buyout result URL for this market search"
                );
            }
            let mut history = vec![];
            if let Some(p) = prior {
                ensure!(
                    item::fingerprint(&p.item) == key,
                    "Use a new ID for different gear"
                );
                ensure!(
                    p.observed().is_none_or(|t| t <= delta.observed),
                    "Earlier than the previous ask"
                );
                if let Some(t) = &p.empty_result_at {
                    ensure!(
                        delta.observed > storage::parse_time(t)?,
                        "Older than an empty result"
                    );
                }
                if p.issue(&self.league, false).is_some() {
                    ensure!(
                        delta.url.is_some(),
                        "Supply the verified Instant Buyout result again with --url"
                    );
                }
                history = p.ask_history.clone();
                history.push(Ask {
                    price: p.price.clone(),
                    observed_at: p
                        .observed_at
                        .clone()
                        .unwrap_or_else(|| storage::timestamp(at)),
                    time_source: p.time_source.clone(),
                    trade_url: p.trade_url.clone(),
                });
            }
            let entry = Offer {
                id: id.into(),
                slots,
                item: item.raw,
                price: Some(delta.price),
                observed_at: Some(storage::timestamp(delta.observed)),
                trade_url: url,
                ask_history: history,
                ..Default::default()
            };
            if let Some(i) = pos {
                next.listings[i] = entry.clone();
            } else {
                next.listings.push(entry.clone());
            }
            (entry, if delta.update { "updated" } else { "added" })
        } else {
            let mut e = next
                .listings
                .remove(pos.context("Choose an active offer to withdraw")?);
            e.withdrawn_at = Some(storage::timestamp(at));
            next.withdrawn.push(e.clone());
            (e, "withdrawn")
        };
        next.market_checks.retain(|_, r| r.fresh(at));
        if let Some(u) = prior.and_then(|p| p.trade_url.as_ref())
            && let Ok(k) = trade::search_key(u, &s.league)
        {
            next.market_checks.remove(&k);
        }
        next.requires_buyout_url = require || entry.trade_url.is_some();
        next.validate(s, at)?;
        let item = Item::parse(&entry.item)?;
        let level = item.requirements.level;
        let window = if level == 0 {
            "unknown"
        } else if level > layout.level {
            "future"
        } else {
            "current"
        };
        let link = if status == "withdrawn" {
            None
        } else {
            Some(entry.recheck(&s.league, next.requires_link(), at)?)
        };
        let report = json!({"league":s.league,"character":s.name,"status":status,"listing_id":entry.id,"trade_link":link,
            "required_level":(level>0).then_some(level),"window":window,"stale":entry.stale(at),"name":item.name,
            "slots":entry.slots,"price":entry.price,"observed_at":entry.observed_at,"ask_history":entry.ask_history,
            "listings":next.listings.len(),"snapshot":storage::timestamp(s.synced)});
        *self = next;
        Ok(report)
    }
}
pub fn purchase(
    db: &mut Connection,
    s: &Snapshot,
    label: &str,
    id: &str,
    paid: &Amounts,
    equip: Option<&str>,
    at: i64,
) -> Result<Value> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let plan = super::get(&tx, s, label)?;
    let e = plan
        .listings
        .iter()
        .find(|e| e.id == id && e.withdrawn_at.is_none())
        .context("Choose an active offer in this league")?;
    let ask = e.price.as_ref().context("Purchase needs a priced offer")?;
    let report = purchases::record(
        &tx,
        s,
        purchases::Sale {
            label,
            listing: id,
            raw: &e.item,
            ask,
            observed: e.observed(),
            paid,
            equip,
        },
        at,
    )?;
    tx.commit()?;
    Ok(report)
}
