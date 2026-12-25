//! PoB2 TradeHelpers and TradeSiteStats filter IDs.
//! Relaxed rare filters adapted from Exiled Exchange 2, Kvan7/Exiled-Exchange-2
//! a025aebee21c7cda8076186806df482bba791204. See third_party/Exiled-Exchange-2.LICENSE.
use super::{encode, price_key};
use crate::item::Item;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
struct Mapping {
    categories: BTreeMap<String, String>,
    explicit: BTreeMap<String, u64>,
    totals: BTreeMap<String, String>,
    skills: BTreeMap<String, u64>,
    currencies: BTreeMap<String, String>,
}
static MAP: LazyLock<Mapping> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../assets/trade.json")).unwrap());
pub fn category(kind: &str) -> Option<&'static str> {
    MAP.categories.get(kind).map(String::as_str)
}
pub fn currency(kind: &str) -> Option<&'static str> {
    MAP.currencies.get(kind).map(String::as_str)
}
pub fn explicit(stat: &str, kind: &str) -> Option<String> {
    let id = if stat == "attack_speed" && category(kind).is_some_and(|s| s.starts_with("weapon.")) {
        210067635
    } else {
        *MAP.explicit.get(stat)?
    };
    Some(format!("explicit.stat_{id}"))
}
pub fn total(stat: &str, kind: &str) -> Option<String> {
    MAP.totals
        .get(stat)
        .cloned()
        .or_else(|| explicit(stat, kind))
}
pub fn comparable(item: &Item) -> Vec<Value> {
    let mut stats = vec![];
    let mut values = BTreeMap::<String, Vec<f64>>::new();
    for r in item.rolls.iter().filter(|r| !r.implicit) {
        if stats.is_empty()
            && let Some((n, skill)) = r.line.split_once(" to ")
            && let Ok(count) = n.parse::<u32>()
            && let Some(s) = skill
                .trim_start_matches("the ")
                .strip_prefix("Level of all ")
            && let Some(class) = s
                .strip_suffix("Skills")
                .or_else(|| s.strip_suffix("Skill Gems"))
            && let Some(id) = MAP.skills.get(class.trim())
        {
            stats.push(json!({"id":format!("explicit.stat_{id}"),"value":{"min":count}}));
        }
        if let Some(fields) = &r.values {
            for (key, n) in fields {
                let key = match key.as_str() {
                    "flat_physical" if r.line.ends_with(" to Attacks") => "flat_to_attacks",
                    "flat_elemental" if r.line.ends_with("Fire Damage") => "flat_fire",
                    "flat_elemental" if r.line.ends_with("Cold Damage") => "flat_cold",
                    "flat_elemental" if r.line.ends_with("Lightning Damage") => "flat_lightning",
                    other => other,
                };
                values.entry(key.to_owned()).or_default().push(*n)
            }
        }
    }
    let mut weighted = vec![];
    for (key, target) in [
        ("speed", 30.),
        ("spirit", 40.),
        ("spell_pct", 100.),
        ("physical_pct", 140.),
        ("flat_physical", 36.),
        ("flat_fire", 40.),
        ("flat_cold", 40.),
        ("flat_lightning", 40.),
        ("flat_to_attacks", 20.),
        ("attack_speed", 20.),
        ("cast_speed", 20.),
        ("life", 115.),
        ("chaos", 30.),
        ("fire", 40.),
        ("cold", 40.),
        ("lightning", 40.),
        ("rarity", 25.),
        ("strength", 45.),
        ("dexterity", 45.),
        ("intelligence", 45.),
        ("mana", 150.),
        ("energy_shield", 85.),
    ] {
        let n = if MAP.totals.contains_key(key) {
            item.stat(key)
        } else if let Some([one]) = values.get(key).map(Vec::as_slice) {
            *one
        } else {
            continue;
        };
        if n > 0.
            && let Some(id) = total(key, &item.kind)
        {
            let minimum = if key == "speed" { n } else { n * 0.9 }.floor().max(1.) as u64;
            weighted.push((n / target, json!({"id":id,"value":{"min":minimum}})));
        }
    }
    weighted.sort_by(|a, b| b.0.total_cmp(&a.0));
    stats.extend(weighted.into_iter().map(|(_, stat)| stat));
    stats.truncate(3);
    stats
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Search {
    pub key: String,
    pub url: String,
    pub broader_url: Option<String>,
    pub exact_url: Option<String>,
    pub exact_key: Option<String>,
    pub base_key: Option<String>,
    pub engine: Option<String>,
}
pub fn signature(item: &Item) -> Value {
    let mut rolls: Vec<_> = item
        .rolls
        .iter()
        .filter(|r| {
            r.values.is_some()
                || r.line
                    .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-'))
                || [
                    "adds ", "gain ", "damage ", "grants ", "life ", "leech ", "leeches ",
                ]
                .iter()
                .any(|k| r.line.to_lowercase().starts_with(k))
        })
        .map(|r| &r.line)
        .collect();
    rolls.sort();
    let mut seq = vec![
        json!(&item.rarity),
        json!(&item.base),
        json!(item.item_level),
        json!(item.quality),
        json!(item.sockets.count),
        json!(item.sockets.occupied),
        json!(&item.sockets.headers),
        json!(rolls),
    ];
    if !item.sockets.effects.is_empty() {
        let mut list = item.sockets.effects.clone();
        list.sort();
        seq.push(json!(list));
    }
    if item.rarity == "Unique" {
        seq.extend([
            json!(&item.name),
            json!(&item.variant),
            json!(&item.restricted),
        ]);
    }
    // Preserve otherwise invisible commercial differences (including special
    // implicit effects). Never collapse different rolls onto the same sample.
    let extra: Vec<_> = item
        .rolls
        .iter()
        .filter(|r| r.values.is_none() && !seq[7].as_array().unwrap().iter().any(|v| v == &r.line))
        .map(|r| &r.line)
        .collect();
    if !extra.is_empty() {
        seq.push(json!(extra));
    }
    Value::Array(seq)
}
pub fn query(item: &Item) -> Option<Value> {
    if item.restricted("Mirrored")
        || item.restricted("Unidentified")
        || (item.rarity == "Normal" && item.corrupted())
    {
        return None;
    }
    if item.rarity != "Unique" && item.item_level.is_none() {
        return None;
    }
    if !matches!(item.rarity.as_str(), "Unique" | "Rare") && item.kind.is_empty() {
        return None;
    }
    let mut types = json!({"rarity":{"option":item.rarity.to_lowercase()}});
    if item.rarity == "Normal" {
        types["ilvl"] = json!({"min":item.item_level,"max":item.item_level})
    }
    if item.quality > 0 {
        types["quality"] = json!({"min":item.quality})
    }
    let mut q =
        json!({"stats":[{"type":"and","filters":[]}],"filters":{"type_filters":{"filters":types}}});
    if item.sockets.count > Some(0) && !item.sockets.occupied {
        q["filters"]["equipment_filters"] =
            json!({"disabled":false,"filters":{"rune_sockets":{"min":item.sockets.count}}});
    }
    if item.rarity == "Magic" && item.base == item.name {
        q["filters"]["type_filters"]["filters"]["category"] =
            json!({"option":category(&item.kind)?});
    } else {
        q["type"] = json!(item.base)
    }
    if item.rarity != "Normal" {
        q["filters"]["misc_filters"] =
            json!({"filters":{"corrupted":{"option":item.corrupted().to_string()}}});
    }
    if item.rarity == "Unique" {
        q["name"] = json!(item.name.trim_start_matches("Foulborn "));
        if item.name.starts_with("Foulborn ") {
            q["filters"]["misc_filters"]["filters"]["foulborn_item"] = json!({"option":"true"})
        }
    } else if matches!(item.rarity.as_str(), "Magic" | "Rare") {
        q["stats"][0]["filters"] = json!(comparable(item));
    }
    Some(q)
}
fn relaxed(item: &Item, q: &mut Value) {
    if q["stats"][0]["filters"].as_array().unwrap().is_empty() {
        return;
    }
    if item.base != "Trarthan Cannon"
        && let Some(cat) = category(&item.kind)
    {
        q.as_object_mut().unwrap().remove("type");
        q["filters"]["type_filters"]["filters"]["category"] = json!({"option":cat});
    }
    if item.quality <= 20 {
        q["filters"]["type_filters"]["filters"]
            .as_object_mut()
            .unwrap()
            .remove("quality");
    }
    let elements = ["fire", "cold", "lightning"];
    let sum: f64 = elements.iter().map(|k| item.stat(k)).sum();
    let stats = q["stats"][0]["filters"].as_array_mut().unwrap();
    let is_elem = |v: &Value| elements.iter().any(|k| v["id"] == MAP.totals[*k]);
    if sum > 0.
        && let Some(i) = stats.iter().position(is_elem)
    {
        stats.retain(|v| !is_elem(v));
        stats.insert(i,json!({"id":"pseudo.pseudo_total_elemental_resistance","value":{"min":(sum*0.9).floor().max(1.) as u64}}));
    }
}
fn pair(name: &str, mut q: Value, signature: &Value) -> Result<(String, String, Option<String>)> {
    q["status"] = json!({"option":super::BUYOUT});
    let exact = q.clone();
    let url = encode(name, exact.clone())?;
    let stats = q["stats"][0]["filters"].as_array_mut().unwrap();
    let broader = if stats.len() > 1 {
        stats.pop();
        Some(encode(name, q.clone())?)
    } else if let Some(level) = q
        .pointer_mut("/filters/type_filters/filters/ilvl")
        .and_then(Value::as_object_mut)
    {
        level.remove("max");
        Some(encode(name, q.clone())?)
    } else {
        None
    };
    // Generate the compatibility key from the very queries being encoded.
    // Avoid inflating thousands of URLs during a full catalog render.
    let key = super::query_key(
        name,
        signature,
        std::iter::once(exact).chain(broader.is_some().then_some(q)),
    );
    Ok((key, url, broader))
}
pub fn loot(name: &str, item: &Item, quick: bool) -> Result<Option<Search>> {
    let Some(mut q) = query(item) else {
        return Ok(None);
    };
    let signature = signature(item);
    let mut exact_key = None;
    let mut exact_url = None;
    let mut engine = None;
    if item.rarity == "Rare" && quick {
        let (key, url, _) = pair(name, q.clone(), &signature)?;
        exact_key = Some(key);
        exact_url = Some(url);
        engine = Some("EE2".into());
        relaxed(item, &mut q);
    }
    let (key, url, broader_url) = pair(name, q, &signature)?;
    let base_key =
        if item.rarity == "Normal" && item.item_level >= Some(60) && !item.sockets.occupied {
            Some(price_key(
                name,
                &json!(["normal_base"]),
                &url,
                broader_url.as_deref(),
            )?)
        } else {
            None
        };
    Ok(Some(Search {
        key,
        url,
        broader_url,
        exact_url,
        exact_key,
        base_key,
        engine,
    }))
}

/// Normal crafting bases use the same exact/broader tags as a Quick Loot
/// observation. Keep the signature distinct from an individual implicit roll.
pub fn base(league: &str, base: &str, level: u32, quality: u32, sockets: u32) -> Result<Search> {
    anyhow::ensure!(
        !base.is_empty() && (60..=100).contains(&level) && quality <= 100 && sockets <= 6,
        "Invalid crafting base constraints"
    );
    let mut q = json!({"type":base,"stats":[{"type":"and","filters":[]}],
        "filters":{"type_filters":{"filters":{"rarity":{"option":"normal"},"ilvl":{"min":level,"max":level}}}}});
    if quality > 0 {
        q["filters"]["type_filters"]["filters"]["quality"] = json!({"min":quality});
    }
    if sockets > 0 {
        q["filters"]["equipment_filters"] =
            json!({"disabled":false,"filters":{"rune_sockets":{"min":sockets}}});
    }
    market_search(league, q, &json!(["normal_base"]))
}
pub fn unique(
    league: &str,
    name: &str,
    base: &str,
    variant: &str,
    corrupted: Option<bool>,
) -> Result<Search> {
    let mut q = json!({"name":name.trim_start_matches("Foulborn "),"stats":[{"type":"and","filters":[]}],
        "filters":{"type_filters":{"filters":{"rarity":{"option":"unique"}}}}});
    if !base.is_empty() {
        q["type"] = json!(base)
    }
    if let Some(flag) = corrupted {
        q["filters"]["misc_filters"] = json!({"filters":{"corrupted":{"option":flag.to_string()}}});
    }
    if name.starts_with("Foulborn ") || variant.eq_ignore_ascii_case("foulborn") {
        q["filters"]["misc_filters"]["filters"]["foulborn_item"] = json!({"option":"true"});
    }
    market_search(
        league,
        q,
        &json!(["unique", name, base, variant, corrupted]),
    )
}
fn market_search(league: &str, q: Value, signature: &Value) -> Result<Search> {
    let (key, url, broader_url) = pair(league, q, signature)?;
    Ok(Search {
        key,
        url,
        broader_url,
        exact_key: None,
        exact_url: None,
        base_key: None,
        engine: None,
    })
}
