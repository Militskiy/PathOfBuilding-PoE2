//! Slot searches are generated from supported public share filters. A
//! discovery link can be narrowed to Instant Buyout, an offer cannot.
use super::{buyout, decode, discovery, encode, filters, league, search_key};
use crate::{
    item::{Item, Stats},
    price, storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const RECHECK_TTL: i64 = 300;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ceiling {
    pub unit: String,
    pub max: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Window {
    pub league: String,
    pub category: String,
    pub base: Option<String>,
    pub rarity: Option<String>,
    pub required_level_min: u32,
    pub required_level_max: u32,
    pub minimums: Stats,
    pub price: Option<Ceiling>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Variant {
    pub url: String,
    pub minimums: Stats,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Links {
    pub url: Option<String>,
    pub discovery_url: Option<String>,
    #[serde(default)]
    pub saved_url: Option<String>,
    pub budget_url: Option<String>,
    pub faster_url: Option<String>,
    pub compromise_url: Option<String>,
    pub variants: BTreeMap<String, Variant>,
    pub source: String,
    pub manual_filters: bool,
    pub omitted_filters: Vec<String>,
    pub availability_checked: bool,
}
impl Links {
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        [
            ("discovery", self.discovery_url.as_deref()),
            ("compromise", self.compromise_url.as_deref()),
            ("faster", self.faster_url.as_deref()),
            (
                "saved",
                self.saved_url
                    .as_deref()
                    .filter(|s| Some(*s) != self.discovery_url.as_deref()),
            ),
            ("budget", self.budget_url.as_deref()),
        ]
        .into_iter()
        .filter_map(|(name, v)| v.map(|url| (name, url)))
        .chain(
            self.variants
                .iter()
                .map(|(k, v)| (k.as_str(), v.url.as_str())),
        )
    }
}
fn stat_id(category: &str, key: &str) -> Option<String> {
    let stat =
        if key == "flat_physical" && matches!(category, "ring" | "gloves" | "amulet" | "quiver") {
            "flat_to_attacks"
        } else {
            key
        };
    filters::total(stat, category)
}
fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < 9_007_199_254_740_992. {
        json!(n as i64)
    } else {
        json!(n)
    }
}
impl Window {
    pub fn current(name: &str, category: &str, level: u32) -> Self {
        Self {
            league: name.into(),
            category: category.into(),
            required_level_min: 1,
            required_level_max: level,
            ..Default::default()
        }
    }
    pub fn future(&self, level: u32) -> Result<Self> {
        ensure!(
            level > self.required_level_max && level <= 100,
            "Future window must end above the current level and at most 100"
        );
        Ok(Self {
            required_level_min: self.required_level_max + 1,
            required_level_max: level,
            ..self.clone()
        })
    }
    fn query(&self, omitted: &mut Vec<String>) -> Result<Option<Value>> {
        league(&self.league)?;
        ensure!(
            self.required_level_min > 0
                && self.required_level_min <= self.required_level_max
                && self.required_level_max <= 100,
            "Invalid required level range"
        );
        let mut types = json!({});
        let mut q = json!({"filters":{},"stats":[{"type":"and","filters":[]}]});
        if let Some(cat) = filters::category(&self.category) {
            types["category"] = json!({"option":cat})
        } else {
            omitted.push("category".into())
        }
        if let Some(base) = &self.base {
            ensure!(
                !base.trim().is_empty() && base.len() <= 240 && !base.chars().any(char::is_control),
                "Invalid base type"
            );
            q["type"] = json!(base);
        }
        if types.get("category").is_none() && self.base.is_none() {
            return Ok(None);
        }
        if let Some(rarity) = self.rarity.as_ref().map(|s| s.to_lowercase()) {
            ensure!(
                matches!(
                    rarity.as_str(),
                    "normal" | "magic" | "rare" | "unique" | "nonunique"
                ),
                "Unknown rarity"
            );
            types["rarity"] = json!({"option":rarity})
        }
        let mut level = json!({"max":self.required_level_max});
        if self.required_level_min > 1 {
            level["min"] = json!(self.required_level_min)
        }
        q["filters"]["req_filters"] = json!({"filters":{"lvl":level}});
        if types.as_object().is_some_and(|o| !o.is_empty()) {
            q["filters"]["type_filters"] = json!({"filters":types})
        }
        ensure!(self.minimums.len() <= 32, "Too many stat minimums");
        let mut stats = BTreeMap::<String, f64>::new();
        for (key, value) in &self.minimums {
            ensure!(
                value.is_finite() && *value >= 0.,
                "Minimums must be non-negative"
            );
            if *value == 0. {
                continue;
            }
            if let Some(id) = stat_id(&self.category, key) {
                let min = stats.entry(id).or_default();
                *min = min.max(*value)
            } else {
                omitted.push(key.clone())
            }
        }
        q["stats"][0]["filters"] = Value::Array(
            stats
                .into_iter()
                .map(|(id, v)| json!({"id":id,"value":{"min":number(v)}}))
                .collect(),
        );
        Ok(Some(q))
    }
    pub fn links(
        &self,
        saved: Option<&str>,
        targets: &Stats,
        removed: &BTreeSet<String>,
        optional: &BTreeSet<String>,
    ) -> Result<Links> {
        let mut omitted = vec![];
        let q = self.query(&mut omitted)?;
        let saved = if let Some(link) = saved {
            match decode(link, &self.league) {
                Ok(raw) => Some(encode(&self.league, raw)?),
                Err(_) => {
                    omitted.push("saved_url".into());
                    None
                }
            }
        } else {
            None
        };
        let primary = if let Some(q) = &q {
            Some(encode(&self.league, q.clone())?)
        } else {
            saved
                .as_deref()
                .map(|s| discovery(s, &self.league))
                .transpose()?
        };
        let mut budget = None;
        if let (Some(mut query), Some(ceiling)) = (q.clone(), &self.price) {
            if let Some(currency) = filters::currency(&ceiling.unit)
                && price::positive(ceiling.max).is_ok()
            {
                query["filters"]["trade_filters"] =
                    json!({"filters":{"price":{"option":currency,"max":number(ceiling.max)}}});
                budget = Some(encode(&self.league, query)?)
            } else {
                omitted.push("price".into())
            }
        }
        let mut variants = BTreeMap::new();
        let mut faster = None;
        let mut compromise = None;
        if q.is_some() {
            for (key, n) in targets {
                if removed.contains(key)
                    || stat_id(&self.category, key).is_none()
                    || *n <= self.minimums.get(key).copied().unwrap_or_default()
                {
                    continue;
                }
                let mut next = self.clone();
                next.minimums.insert(key.clone(), *n);
                let url = encode(
                    &self.league,
                    next.query(&mut vec![])?.context("Missing variant")?,
                )?;
                if key == "speed" && self.category == "boots" {
                    faster = Some(url.clone());
                }
                variants.insert(
                    key.clone(),
                    Variant {
                        url,
                        minimums: next.minimums,
                    },
                );
            }
            // Relax only preferences explicitly designated as optional. Keep
            // the required minimums, category, rarity and exact level window.
            let mut cheaper = self.clone();
            cheaper.minimums.retain(|k, _| !optional.contains(k));
            let wider = encode(
                &self.league,
                cheaper.query(&mut vec![])?.context("Missing compromise")?,
            )?;
            if primary.as_ref() != Some(&wider) {
                compromise = Some(wider)
            }
        }
        let source = if saved.is_some() {
            "supplied"
        } else if primary.is_some() {
            "filters"
        } else {
            "manual"
        };
        Ok(Links {
            manual_filters: saved.is_some() || !omitted.is_empty(),
            // An old supplied search is reference material. Edits and future
            // windows always lead to the newly built, uncapped discovery URL.
            url: primary.clone(),
            discovery_url: primary,
            saved_url: saved,
            budget_url: budget,
            faster_url: faster,
            variants,
            compromise_url: compromise,
            source: source.into(),
            omitted_filters: omitted,
            availability_checked: false,
        })
    }
}
/// An observation and availability are separate. A failed provider, an
/// empty result, and an unverified URL have different recovery actions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceState {
    Unavailable,
    NoMatches,
    Unverified,
    Historical,
    Reviewed,
    Withdrawn,
}
pub fn state(
    league: &str,
    link: Option<&str>,
    observed: Option<i64>,
    matches: Option<u32>,
    available: bool,
    at: i64,
) -> EvidenceState {
    if !available {
        return EvidenceState::Unavailable;
    }
    if link.is_none_or(|url| buyout(url, league).is_err()) {
        return EvidenceState::Unverified;
    }
    let Some(stamp) = observed.filter(|n| *n <= at) else {
        return EvidenceState::Unverified;
    };
    if matches == Some(0) {
        return EvidenceState::NoMatches;
    }
    if at - stamp >= RECHECK_TTL {
        return EvidenceState::Historical;
    }
    EvidenceState::Reviewed
}
fn roll_filters(item: &Item) -> Vec<Value> {
    let mut distinct = BTreeMap::<&str, Vec<f64>>::new();
    for r in item.rolls.iter().filter(|r| !r.implicit) {
        let Some(values) = &r.values else { continue };
        if values.len() == 3
            && ["fire", "cold", "lightning"]
                .iter()
                .all(|&k| values.get(k).is_some_and(|v| Some(v) == values.get("fire")))
        {
            distinct
                .entry("all_elemental")
                .or_default()
                .push(values["fire"]);
            continue;
        }
        if values.len() != 1 {
            continue;
        }
        let (key, v) = values.iter().next().unwrap();
        if key.ends_with("_leech") && !r.line.contains("Physical Attack Damage") {
            continue;
        }
        let key = if key == "flat_physical" && r.line.to_lowercase().ends_with(" to attacks") {
            "flat_to_attacks"
        } else {
            key
        };
        distinct.entry(key).or_default().push(*v);
    }
    let mut result = vec![];
    for key in [
        "fire",
        "cold",
        "lightning",
        "chaos",
        "speed",
        "life",
        "mana",
        "melee",
        "life_leech",
        "mana_leech",
        "strength",
        "dexterity",
        "intelligence",
        "rarity",
        "attack_speed",
        "cast_speed",
        "skill_speed",
        "physical_pct",
        "flat_physical",
        "flat_to_attacks",
        "all_elemental",
        "life_regen",
    ] {
        if let Some([v]) = distinct.get(key).map(Vec::as_slice)
            && *v >= 1.
            && let Some(id) = filters::explicit(key, &item.kind)
        {
            let mut bounds = json!({"min":number(v.floor())});
            if v.fract() == 0. || matches!(key, "flat_physical" | "flat_to_attacks") {
                bounds["max"] = number(v.ceil())
            } else if key == "life_regen" {
                bounds = json!({"min":v,"max":v})
            }
            result.push(json!({"id":id,"value":bounds}));
            if result.len() == 3 {
                break;
            }
        }
    }
    result
}
/// Check the visible identity constraints in an original result before
/// accepting a supplied offer. It is still the player who verifies the listing.
pub fn matches_item(url: &str, league: &str, item: &Item) -> Result<()> {
    let q = buyout(url, league)?;
    if let Some(base) = q.get("type") {
        let base = base
            .as_str()
            .or_else(|| base["option"].as_str())
            .context("Unsupported base filter")?;
        ensure!(
            base == item.base || item.rarity == "Magic" && item.name.contains(base),
            "Offer base differs from search"
        );
    }
    if let Some(name) = q.get("name") {
        ensure!(
            name == item.name.trim_start_matches("Foulborn "),
            "Offer name differs from search"
        )
    }
    let types = &q["filters"]["type_filters"]["filters"];
    if let Some(kind) = types["category"]["option"].as_str() {
        ensure!(
            Some(kind) == filters::category(&item.kind),
            "Offer category differs from search"
        )
    }
    if let Some(rarity) = types["rarity"]["option"].as_str() {
        ensure!(
            rarity.eq_ignore_ascii_case(&item.rarity)
                || rarity == "nonunique" && item.rarity != "Unique",
            "Offer rarity differs from search"
        );
    }
    let query = &q["filters"]["misc_filters"]["filters"];
    if let Some(flag) = query["corrupted"]["option"].as_str() {
        ensure!(
            flag == item.corrupted().to_string(),
            "Offer corruption differs from search"
        )
    }
    if let Some(flag) = query["foulborn_item"]["option"].as_str() {
        let foul = item.name.starts_with("Foulborn ")
            || item
                .variant
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("foulborn"));
        ensure!(
            flag == foul.to_string(),
            "Offer variant differs from search"
        )
    }
    let equipment = &q["filters"]["equipment_filters"]["filters"];
    for (label, limits, value) in [
        ("item level", &types["ilvl"], item.item_level),
        (
            "required level",
            &q["filters"]["req_filters"]["filters"]["lvl"],
            Some(item.requirements.level).filter(|n| *n > 0),
        ),
        ("quality", &types["quality"], Some(item.quality)),
        ("quality", &equipment["quality"], Some(item.quality)),
        (
            "empty sockets",
            &equipment["rune_sockets"],
            item.sockets.count.filter(|_| !item.sockets.occupied),
        ),
    ] {
        if limits.is_null() {
            continue;
        }
        let n = value.with_context(|| format!("Cannot verify offer {label}"))? as f64;
        ensure!(
            limits.is_object()
                && (limits.get("min").is_some() || limits.get("max").is_some())
                && limits
                    .get("min")
                    .is_none_or(|v| v.as_f64().is_some_and(|limit| n >= limit))
                && limits
                    .get("max")
                    .is_none_or(|v| v.as_f64().is_some_and(|limit| n <= limit)),
            "Offer {label} outside result window"
        );
    }
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfferLink {
    pub name: String,
    pub base: String,
    pub source: String,
    pub url: Option<String>,
    pub recheck_reason: Option<String>,
    pub observed_at: Option<String>,
    pub stale: bool,
    pub time_unknown: bool,
    pub availability_verified: bool,
}
pub fn recheck(
    league: &str,
    item: &Item,
    url: Option<&str>,
    reason: Option<&str>,
    observed: Option<i64>,
    at: i64,
) -> Result<OfferLink> {
    let mut link = OfferLink {
        name: item.name.clone(),
        base: item.base.clone(),
        source: "manual".into(),
        url: None,
        recheck_reason: reason.map(str::to_owned),
        observed_at: observed.map(storage::timestamp),
        stale: observed.is_none_or(|s| !(0..price::BALLPARK).contains(&(at - s))),
        time_unknown: observed.is_none(),
        availability_verified: false,
    };
    if let Some(url) = url
        && reason.is_none()
        && matches_item(url, league, item).is_ok()
    {
        link.source = "supplied".into();
        link.url = Some(url.into());
        return Ok(link);
    }
    if reason.is_none() {
        link.recheck_reason =
            Some("Verify this price and the original rolls in Instant Buyout.".into());
    }
    let mut q = json!({"filters":{"type_filters":{"filters":{"rarity":{"option":item.rarity.to_lowercase()}}},
        "misc_filters":{"filters":{"corrupted":{"option":item.corrupted().to_string()}}}}});
    if item.rarity == "Magic" && item.base == item.name {
        let Some(cat) = filters::category(&item.kind) else {
            return Ok(link);
        };
        q["filters"]["type_filters"]["filters"]["category"] = json!({"option":cat});
        link.source = "category".into();
    } else {
        q["type"] = json!(item.base);
        link.source = "base".into();
    }
    if item.rarity == "Unique" && !item.restricted("Unidentified") {
        q["name"] = json!(item.name.trim_start_matches("Foulborn "));
        if item.name.starts_with("Foulborn ") {
            q["filters"]["misc_filters"]["filters"]["foulborn_item"] = json!({"option":"true"})
        }
        link.source = "unique".into()
    } else {
        let stats = roll_filters(item);
        if !stats.is_empty() {
            q["stats"] = json!([{"type":"and","filters":stats}]);
            link.source = "matching_rolls".into()
        }
    }
    link.url = Some(encode(league, q)?);
    Ok(link)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finalist {
    pub key: String,
    pub url: String,
    pub offers: Vec<String>,
}
/// Finalists with the same original search share one recheck. A broad
/// generated fallback never retroactively verifies an old listing.
pub fn finalists<'a>(
    league: &str,
    offers: impl IntoIterator<Item = (&'a str, &'a OfferLink)>,
) -> Result<Vec<Finalist>> {
    let mut jobs = BTreeMap::<String, Finalist>::new();
    for (id, offer) in offers {
        if offer.source != "supplied" {
            continue;
        }
        let Some(url) = &offer.url else {
            bail!("Missing original offer URL")
        };
        let key = search_key(url, league)?;
        let job = jobs.entry(key.clone()).or_insert_with(|| Finalist {
            key,
            url: url.clone(),
            offers: vec![],
        });
        if !job.offers.iter().any(|s| s == id) {
            job.offers.push(id.into())
        }
    }
    Ok(jobs.into_values().collect())
}
