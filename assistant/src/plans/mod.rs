//! Player-entered shortlists and review outcomes. No listing API requests.
//! A generated recheck link is never evidence of a sale or current availability.
pub mod budget;
pub mod filters;
pub mod offers;
pub mod queue;
use crate::{
    build::Layout,
    gear,
    item::{self, Item},
    money::{self, Amounts},
    profiles, purchases,
    snapshots::Snapshot,
    storage,
    trade::{self, links},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ask {
    pub price: Option<Amounts>,
    pub observed_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_url: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Offer {
    pub id: String,
    pub slots: Vec<String>,
    pub item: String,
    pub price: Option<Amounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league: Option<String>,
    #[serde(default)]
    pub observed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_status: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instant_buyout: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_result_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn_at: Option<String>,
    #[serde(default)]
    pub ask_history: Vec<Ask>,
}
impl Offer {
    pub fn observed(&self) -> Option<i64> {
        if self.time_source.as_deref() == Some("import") {
            return None;
        }
        self.observed_at
            .as_deref()
            .and_then(|v| storage::parse_time(v).ok())
    }
    pub fn stale(&self, at: i64) -> bool {
        self.observed()
            .is_none_or(|t| !(0..=86400).contains(&at.saturating_sub(t)))
    }
    pub(crate) fn rejected_status(&self) -> bool {
        self.instant_buyout == Some(false)
            || [&self.status, &self.trade_status]
                .into_iter()
                .flatten()
                .any(|v| {
                    v != trade::BUYOUT
                        && v != "Instant Buyout"
                        && *v != json!({"option":trade::BUYOUT})
                })
    }
    pub fn issue(&self, league: &str, require_link: bool) -> Option<String> {
        if self.withdrawn_at.is_some() {
            return Some("Withdrawn offer".into());
        }
        if self.empty_result_at.is_some() {
            return Some(
                "Latest Instant Buyout check returned no matches. Recheck this offer.".into(),
            );
        }
        if self.rejected_status() {
            return Some("Offer is not confirmed as Instant Buyout".into());
        }
        if let Some(url) = &self.trade_url {
            if let Err(e) =
                Item::parse(&self.item).and_then(|i| links::matches_item(url, league, &i))
            {
                return Some(e.to_string());
            }
        } else if require_link {
            return Some("Missing original Instant Buyout result URL".into());
        }
        None
    }
    pub fn recheck(&self, league: &str, require_link: bool, at: i64) -> Result<links::OfferLink> {
        links::recheck(
            league,
            &Item::parse(&self.item)?,
            self.trade_url.as_deref(),
            self.issue(league, require_link).as_deref(),
            self.observed(),
            at,
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub matches: u32,
    pub observed_at: String,
}
impl Check {
    pub fn fresh(&self, at: i64) -> bool {
        storage::parse_time(&self.observed_at)
            .is_ok_and(|t| (0..links::RECHECK_TTL).contains(&at.saturating_sub(t)))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Plan {
    pub league: String,
    pub slots: Vec<String>,
    pub budget: budget::Terms,
    #[serde(default)]
    pub listings: Vec<Offer>,
    #[serde(default)]
    pub withdrawn: Vec<Offer>,
    #[serde(default)]
    pub assisted: filters::Assisted,
    #[serde(default)]
    pub search_urls: Vec<String>,
    #[serde(default)]
    pub market_checks: BTreeMap<String, Check>,
    #[serde(default)]
    pub requires_buyout_url: bool,
    #[serde(skip)]
    pub revision: Option<i64>,
}
pub fn token(text: &str) -> Result<()> {
    ensure!(
        !text.is_empty()
            && text.trim() == text
            && text.len() <= 256
            && !text.chars().any(char::is_control),
        "Use a short nonblank label without surrounding spaces"
    );
    Ok(())
}
pub fn check_id(id: &str) -> Result<()> {
    token(id)?;
    let lower = id.to_ascii_lowercase();
    ensure!(
        !["stash:", "purchase:", "owned:", "current:"]
            .iter()
            .any(|prefix| lower.starts_with(prefix)),
        "Reserved listing prefix"
    );
    Ok(())
}
pub fn check_slots(s: &Snapshot, slots: &[String]) -> Result<Layout> {
    let layout = Layout::from_xml(&s.current_xml()?)?;
    let mut seen = BTreeSet::new();
    ensure!(
        !slots.is_empty()
            && slots.iter().all(|slot| seen.insert(slot)
                && profiles::active(slot, &layout)
                && !filters::compatible(slot, &layout).is_empty()),
        "Select distinct active equipment slots"
    );
    Ok(layout)
}
impl Plan {
    pub fn owned(s: &Snapshot, slots: Vec<String>) -> Result<Self> {
        check_slots(s, &slots)?;
        Ok(Self {
            league: s.league.clone(),
            slots,
            budget: budget::Terms {
                balances: budget::Source::Fixed(Amounts::new()),
                ..Default::default()
            },
            ..Default::default()
        })
    }
    pub fn requires_link(&self) -> bool {
        self.requires_buyout_url
            || !self.search_urls.is_empty()
            || !self.market_checks.is_empty()
            || self
                .assisted
                .edits
                .values()
                .any(|e| e.url.is_some() || e.future_url.is_some())
            || self.listings.iter().chain(&self.withdrawn).any(|e| {
                e.trade_url.is_some()
                    || e.status.is_some()
                    || e.trade_status.is_some()
                    || e.instant_buyout.is_some()
            })
    }
    pub fn validate(&self, s: &Snapshot, at: i64) -> Result<()> {
        ensure!(
            self.league == s.league,
            "Search belongs to a different league"
        );
        let layout = check_slots(s, &self.slots)?;
        self.assisted.validate(&layout, &s.league, &self.slots)?;
        self.validate_records(s, at, Some(&layout))
    }
    pub(crate) fn validate_records(
        &self,
        s: &Snapshot,
        at: i64,
        layout: Option<&Layout>,
    ) -> Result<()> {
        for (key, check) in &self.market_checks {
            ensure!(
                key.len() == 24
                    && key.bytes().all(|c| c.is_ascii_hexdigit())
                    && storage::parse_time(&check.observed_at)? <= at,
                "Invalid saved market observation"
            );
        }
        let mut seen = BTreeSet::new();
        for url in &self.search_urls {
            trade::buyout(url, &s.league)?;
        }
        for e in self.listings.iter().chain(&self.withdrawn) {
            check_id(&e.id)?;
            ensure!(
                seen.insert(&e.id) && e.league.as_ref().is_none_or(|l| *l == s.league),
                "Duplicate offer or wrong league"
            );
            let item = Item::parse(&e.item)?;
            let fits = layout.map(|l| gear::positions(&item, l));
            let mut used = BTreeSet::new();
            ensure!(
                !e.slots.is_empty()
                    && e.slots.iter().all(|n| used.insert(n)
                        && self.slots.contains(n)
                        && (e.withdrawn_at.is_some()
                            || fits.as_ref().is_none_or(|v| v.contains(n)))),
                "Offer {} does not fit its selected slots",
                e.id
            );
            ensure!(
                e.status.is_none() && e.trade_status.is_none() || !e.rejected_status(),
                "Invalid saved offer status"
            );
            if let Some(ask) = &e.price {
                validate_ask(ask)?;
            }
            if let Some(v) = &e.trade_url {
                links::matches_item(v, &s.league, &item)?;
            }
            for t in [&e.observed_at, &e.empty_result_at, &e.withdrawn_at]
                .into_iter()
                .flatten()
            {
                ensure!(
                    storage::parse_time(t)? <= at,
                    "Offer time cannot be in the future"
                );
            }
            for previous in &e.ask_history {
                ensure!(
                    storage::parse_time(&previous.observed_at)? <= at,
                    "Invalid prior observation"
                );
                if let Some(ask) = &previous.price {
                    validate_ask(ask)?;
                }
                if let Some(url) = &previous.trade_url {
                    links::matches_item(url, &s.league, &item)?;
                }
            }
        }
        Ok(())
    }
    pub fn import(value: Value, s: &Snapshot, at: i64) -> Result<Self> {
        let mut plan: Self = serde_json::from_value(value)?;
        // External files never establish reviewed breadth.
        plan.market_checks.clear();
        for e in plan.listings.iter_mut().chain(&mut plan.withdrawn) {
            ensure!(!e.rejected_status(), "Supply only Instant Buyout offers");
            if e.observed_at.is_none() {
                e.observed_at = Some(storage::timestamp(at));
                e.time_source = Some("import".into());
            }
        }
        plan.validate(s, at)?;
        Ok(plan)
    }
    /// Keep a strict plan strict even after withdrawing the only linked offer.
    pub fn exclude_paid(
        &self,
        db: &Connection,
        s: &Snapshot,
        at: i64,
    ) -> Result<(Self, BTreeMap<String, i64>)> {
        let mut paid = BTreeMap::new();
        for r in purchases::receipts(db, s, at)? {
            for key in r.aliases {
                paid.insert(key, r.purchase_id);
            }
        }
        let mut active = self.clone();
        let mut matched = BTreeMap::new();
        active.requires_buyout_url = self.requires_link();
        active.listings.retain(|e| {
            if let Some(id) = paid.get(&item::fingerprint(&e.item)) {
                matched.insert(e.id.clone(), *id);
                false
            } else {
                true
            }
        });
        Ok((active, matched))
    }
    pub fn links(&self, s: &Snapshot, ids: &[String], at: i64) -> Result<Value> {
        let gear = Layout::from_xml(&s.current_xml()?)?;
        let require = self.requires_link();
        let mut out = json!({});
        for offer in &self.listings {
            if !ids.is_empty() && !ids.contains(&offer.id) {
                continue;
            }
            let key = item::fingerprint(&offer.item);
            let matches = gear
                .gear
                .iter()
                .filter(|(_, r)| item::fingerprint(r) == key)
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>();
            let mut row = json!(offer.recheck(&s.league, require, at)?);
            row["price"] = json!(offer.price);
            row["slots"] = json!(offer.slots);
            if !matches.is_empty() {
                row["matching_equipped_slots"] = json!(matches);
            }
            row["id"] = json!(offer.id);
            out[&offer.id] = row;
        }
        ensure!(
            ids.iter().all(|id| out.get(id).is_some()),
            "Unknown or withdrawn offer"
        );
        Ok(out)
    }
    pub fn display(&self) -> Result<Value> {
        let mut view = json!(self);
        view.as_object_mut().unwrap().remove("market_checks");
        view["search_urls"] = json!(
            self.search_urls
                .iter()
                .filter(|u| trade::buyout(u, &self.league).is_ok())
                .collect::<Vec<_>>()
        );
        for edit in view["assisted"]["edits"]
            .as_object_mut()
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            for key in ["url", "future_url"] {
                if edit[key]
                    .as_str()
                    .is_some_and(|url| trade::buyout(url, &self.league).is_err())
                {
                    edit.as_object_mut().unwrap().remove(key);
                }
            }
        }
        for (field, offers) in [("listings", &self.listings), ("withdrawn", &self.withdrawn)] {
            for (row, e) in view[field].as_array_mut().unwrap().iter_mut().zip(offers) {
                if let Some(reason) = e.issue(&self.league, self.requires_link()) {
                    row.as_object_mut().unwrap().remove("trade_url");
                    row["instant_buyout"] = Value::Null;
                    row["recheck_reason"] = json!(reason);
                }
                for ask in row["ask_history"].as_array_mut().unwrap() {
                    if ask["trade_url"]
                        .as_str()
                        .is_some_and(|u| trade::buyout(u, &self.league).is_err())
                    {
                        ask.as_object_mut().unwrap().remove("trade_url");
                    }
                }
            }
        }
        Ok(view)
    }
}
fn validate_ask(ask: &Amounts) -> Result<()> {
    ensure!(ask.len() == 1, "Use one positive asking price");
    money::validate(ask, true)
}
pub fn get(db: &Connection, s: &Snapshot, label: &str) -> Result<Plan> {
    token(label)?;
    let (text, revision): (String, i64) = db
        .query_row(
            "SELECT payload,revision FROM searches WHERE league=? AND name=? AND label=?",
            params![s.league, s.name, label],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .context("No such saved plan for this character and league")?;
    let mut plan: Plan = serde_json::from_str(&text)
        .context("Unsupported plan format. The original is unchanged.")?;
    ensure!(plan.league == s.league, "Wrong plan league");
    // Stale equipment filters can still be inspected and fixed. An invalid
    // price, duplicate ID or foreign offer must never reach an optimizer.
    plan.validate_records(s, i64::MAX, None)?;
    plan.revision = Some(revision);
    Ok(plan)
}
pub fn save(
    db: &mut Connection,
    s: &Snapshot,
    label: &str,
    plan: &Plan,
    replace: bool,
    at: i64,
) -> Result<()> {
    token(label)?;
    plan.validate(s, at)?;
    let data = serde_json::to_string(plan)?;
    ensure!(data.len() <= 32 * 1024 * 1024, "Plan is too large");
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    ensure!(
        crate::snapshots::require(&tx, &s.league, &s.name)?.revision == s.revision,
        "Character changed during planning"
    );
    plan.budget.resolve(&tx, &s.league, at)?;
    let updated = if let Some(revision) = plan.revision {
        tx.execute("UPDATE searches SET payload=?,updated=?,revision=revision+1 WHERE league=? AND name=? AND label=? AND revision=?",params![data,at,s.league,s.name,label,revision])?
    } else {
        tx.execute("INSERT INTO searches(league,name,label,payload,revision,updated) VALUES(?,?,?,?,1,?) ON CONFLICT(league,name,label) DO UPDATE SET payload=excluded.payload,updated=excluded.updated,revision=searches.revision+1 WHERE ?",params![s.league,s.name,label,data,at,replace])?
    };
    ensure!(
        updated == 1,
        "Search changed or already exists. Review the saved plan first. Use --replace for an intentional replacement."
    );
    tx.commit()?;
    Ok(())
}
