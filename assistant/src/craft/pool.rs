//! Resolve one modifier block at a time. Never count a hybrid twice or
//! invent a free slot when a plain copy has multiple interpretations.
use super::{Method, Side};
use crate::{
    catalog::{self, Affix},
    item::{self, Item},
};
use anyhow::{Result, ensure};
use regex::Regex;
use rusqlite::Connection;
use serde::Serialize;
use std::{collections::BTreeSet, sync::LazyLock};

#[derive(Default, Debug, Serialize, Clone, PartialEq, serde::Deserialize)]
pub struct Count {
    pub prefix: usize,
    pub suffix: usize,
}
impl Count {
    fn add(&mut self, side: &str) {
        match side {
            "prefix" => self.prefix += 1,
            "suffix" => self.suffix += 1,
            _ => (),
        }
    }
    fn on(&self, side: &str) -> usize {
        match side {
            "prefix" => self.prefix,
            "suffix" => self.suffix,
            _ => 0,
        }
    }
}
#[derive(Default, Debug, Serialize)]
pub struct View {
    pub status: &'static str,
    pub evidence: &'static str,
    pub reason: String,
    pub occupied: Count,
    pub open: Count,
    pub blocked_groups: BTreeSet<String>,
    pub redundant: bool,
    pub guaranteed_modifier: Option<&'static str>,
    pub modifier_required_level: u32,
    pub result_rarity: String,
    pub restricted_side: Option<&'static str>,
    pub catalog_version: Option<String>,
    pub matches: Vec<Vec<String>>,
    #[serde(skip)]
    pub possible: Vec<Affix>,
}
impl View {
    fn stop(mut self, status: &'static str, reason: &str) -> Self {
        self.reason = reason.into();
        self.status = status;
        self.possible.clear();
        self
    }
}
static INTERVAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?\d+(?:\.\d+)?").unwrap());
pub fn endpoint(text: &str, high: bool) -> String {
    INTERVAL
        .replace_all(text, |caps: &regex::Captures| {
            let a = caps[1].parse::<f64>().unwrap();
            let b = caps[2].parse::<f64>().unwrap();
            caps[if (a > b) == high { 1 } else { 2 }].to_owned()
        })
        .into_owned()
}
pub(super) fn matches(template: &str, actual: &str) -> bool {
    let mut at = 0;
    let mut rest = actual;
    for caps in INTERVAL.captures_iter(template) {
        let range = caps.get(0).unwrap();
        let Some(tail) = rest.strip_prefix(&template[at..range.start()]) else {
            return false;
        };
        let Some(num) = NUMBER.find(tail) else {
            return false;
        };
        let v = num.as_str().parse::<f64>().unwrap();
        let a = caps[1].parse::<f64>().unwrap();
        let b = caps[2].parse::<f64>().unwrap();
        if v < a.min(b) || v > a.max(b) {
            return false;
        }
        rest = &tail[num.end()..];
        at = range.end();
    }
    rest == &template[at..]
}
pub(super) fn blocks(item: &Item) -> Vec<(&'static str, String)> {
    let mut result: Vec<(&str, String)> = vec![];
    if item.markers.is_empty() {
        return item
            .rolls
            .iter()
            .filter(|r| !r.implicit)
            .map(|r| ("", r.line.clone()))
            .collect();
    }
    let mut section = "";
    let mut implicits = 0;
    for raw in item
        .raw
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with("Item Level: "))
        .skip(1)
    {
        if let Some(n) = raw.strip_prefix("Implicits: ") {
            implicits = n.parse().unwrap_or(0);
            continue;
        }
        if raw.starts_with("---") {
            section = "";
            continue;
        }
        if raw.starts_with("{ ") {
            section = if raw.starts_with("{ Prefix") {
                "prefix"
            } else if raw.starts_with("{ Suffix") {
                "suffix"
            } else {
                "skip"
            };
            if section != "skip" {
                result.push((section, String::new()));
            }
            continue;
        }
        let text = item::rolled_line(raw);
        if section == "skip"
            || text.is_empty()
            || text.contains(':')
            || text.starts_with("Requires ")
            || text.ends_with(" (rune)")
            || text.ends_with(" (enchant)")
        {
            continue;
        }
        if implicits > 0 {
            implicits -= 1;
            continue;
        }
        if text.ends_with(" (implicit)") {
            continue;
        }
        if section.is_empty() {
            result.push(("", text))
        } else if let Some((_, lines)) = result.last_mut() {
            if !lines.is_empty() {
                lines.push('\n')
            }
            lines.push_str(&text)
        }
    }
    result
}
pub fn base(item: &mut Item, catalog: Option<&Connection>, given: Option<&str>) -> Result<()> {
    let mut name = &*item.base;
    let selected = if item.rarity == "Magic" {
        catalog
            .map(|db| catalog::magic_base(db, &item.base))
            .transpose()?
            .flatten()
    } else {
        None
    };
    let text = format!(" {} ", item.base.to_lowercase());
    if let Some(base) = selected.as_deref() {
        name = base;
    } else if item.rarity == "Magic"
        && let Some(s) = given
        && text.contains(&format!(" {} ", s.to_lowercase()))
    {
        name = s
    }
    ensure!(
        given.is_none_or(|v| v.eq_ignore_ascii_case(name)),
        "Supplied base does not match this item"
    );
    if item.base != name {
        let selected = name.to_owned();
        if item.kind.is_empty() {
            item.kind = item::class(&item.class, &selected)
        }
        item.base = selected;
    }
    Ok(())
}
pub fn resolve(item: &Item, db: Option<&Connection>, method: Method) -> Result<View> {
    let promote = matches!(method, Method::Body | Method::Mind);
    let mut view = View {
        result_rarity: if promote {
            "Rare".into()
        } else {
            item.rarity.clone()
        },
        ..Default::default()
    };
    if !matches!(item.rarity.as_str(), "Magic" | "Rare")
        || item.special
        || !item.restricted.is_empty()
        || item.kind.is_empty()
        || item.rarity == "Rare"
            && matches!(item.kind.as_str(), "life_flask" | "mana_flask" | "charm")
    {
        return Ok(view.stop(
            "unsupported",
            "Use a complete, ordinary, identified Magic or Rare item without special restrictions.",
        ));
    }
    if promote && item.rarity != "Magic"
        || matches!(method, Method::Omen(_)) && item.rarity != "Rare"
    {
        return Ok(view.stop(
            "unsupported",
            "An Essence requires Magic equipment. Exaltation requires a Rare item.",
        ));
    }
    let pool = match db {
        None => vec![],
        Some(db) => match catalog::pool(db, &item.base, item.item_level) {
            Ok(p) => p,
            Err(e) if e.downcast_ref::<rusqlite::Error>().is_none() => vec![],
            Err(e) => return Err(e),
        },
    };
    let parts = blocks(item);
    let ids = item
        .raw
        .lines()
        .filter_map(|s| {
            s.trim().split_once(": ").and_then(|(k, id)| match k {
                "Prefix" => Some(("prefix", item::rolled_line(id))),
                "Suffix" => Some(("suffix", item::rolled_line(id))),
                _ => None,
            })
        })
        .collect::<Vec<_>>();
    let labelled =
        !ids.is_empty() || (!parts.is_empty() && parts.iter().all(|(k, _)| !k.is_empty()));
    view.evidence = if !ids.is_empty() {
        "PoB IDs"
    } else if labelled {
        "labels"
    } else {
        "inferred"
    };
    let mut ambiguous = parts.is_empty() || (!labelled && parts.iter().any(|(k, _)| !k.is_empty()));
    let mut families = BTreeSet::new();
    let mut lines = 0;
    for (side, text) in if ids.is_empty() { &parts } else { &ids } {
        let actual = text.to_lowercase();
        let hits = pool
            .iter()
            .filter(|m| {
                (side.is_empty() || m.kind == *side)
                    && if !ids.is_empty() {
                        m.id == *text
                    } else {
                        !m.effect.is_empty() && matches(&m.effect.to_lowercase(), &actual)
                    }
            })
            .collect::<Vec<_>>();
        view.matches
            .push(hits.iter().map(|m| m.id.clone()).collect());
        if !side.is_empty() {
            view.occupied.add(side)
        }
        let Some(first) = hits.first() else {
            ambiguous = true;
            continue;
        };
        if hits
            .iter()
            .any(|m| m.kind != first.kind || m.family != first.family || m.groups != first.groups)
            || first.groups.iter().any(|g| view.blocked_groups.contains(g))
            || !families.insert(first.family.clone())
        {
            ambiguous = true
        }
        view.blocked_groups.extend(first.groups.iter().cloned());
        if side.is_empty() {
            view.occupied.add(&first.kind)
        }
        lines += first.effect.lines().count();
    }
    if !ids.is_empty() && lines != parts.iter().map(|(_, s)| s.lines().count()).sum::<usize>() {
        ambiguous = true
    }
    if !labelled
        && pool.iter().any(|m| {
            m.effect.contains('\n')
                && m.effect.lines().all(|line| {
                    parts
                        .iter()
                        .any(|(_, s)| matches(&line.to_lowercase(), &s.to_lowercase()))
                })
        })
    {
        ambiguous = true
    }
    let mut max = if item.rarity == "Magic" {
        1
    } else if item.kind == "jewel" {
        2
    } else {
        3
    };
    if view.occupied.prefix > max || view.occupied.suffix > max || (!labelled && ambiguous) {
        return Ok(view.stop(
            "unknown",
            "Confirm the base, catalog and occupied sides with advanced modifier labels.",
        ));
    }
    if promote {
        max = 3
    }
    view.open = Count {
        prefix: max - view.occupied.prefix,
        suffix: max - view.occupied.suffix,
    };
    if view.open.prefix + view.open.suffix == 0 {
        return Ok(view.stop("full", "All affix slots are filled. Stop before spending."));
    }
    if ambiguous || item.item_level.unwrap_or_default() == 0 || db.is_none() {
        return Ok(view.stop(
            "unknown",
            "Check the local catalog, item level and modifier groups before spending.",
        ));
    }
    view.possible = pool
        .into_iter()
        .filter(|m| {
            view.open.on(&m.kind) > 0
                && !families.contains(&m.family)
                && !m.groups.iter().any(|g| view.blocked_groups.contains(g))
        })
        .collect();
    view.status = "open";
    if let Method::Omen(side) = method {
        let side = match side {
            Side::Prefix => "prefix",
            Side::Suffix => "suffix",
        };
        view.restricted_side = Some(side);
        if view.open.on(side) == 0 {
            return Ok(view.stop("unsupported", "The requested side is full."));
        }
        view.redundant = view.open.prefix == 0 || view.open.suffix == 0;
        view.possible.retain(|m| m.kind == side);
    }
    if promote {
        return essence(item, db.unwrap(), view, method);
    }
    Ok(view)
}
fn essence(item: &Item, db: &Connection, mut view: View, method: Method) -> Result<View> {
    let version: String = db.query_row(
        "SELECT json_extract(data,'$.version') FROM records WHERE kind='source'",
        [],
        |r| r.get(0),
    )?;
    view.catalog_version = Some(version.clone());
    let name = method.material(item);
    let verified = catalog::lookup(db, "base", name, 6)?.iter().any(|r| {
        r.name == name
            && r.record["release_state"] == "released"
            && r.record["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|v| v == "essence"))
            && catalog::plain(
                r.record["properties"]["description"]
                    .as_str()
                    .unwrap_or_default(),
            )
            .contains("Magic item to a Rare item, adding a guaranteed modifier")
    });
    if !matches!(version.as_str(), "1.0.0.5.3" | "1.0.1.2.2") || !verified {
        return Ok(view.stop(
            "unknown",
            "The installed catalog does not verify this Essence.",
        ));
    }
    // Ordinary Body and Mind only. Cross-checked against the fork's Data/Essence.lua.
    let (id, effect, level) = match (method, item.kind.as_str()) {
        (Method::Body, "amulet" | "boots" | "gloves" | "ring") => {
            ("IncreasedLife6", "+(80-99) to maximum Life", 30)
        }
        (
            Method::Body,
            "belt" | "body_armour" | "helmet" | "tower_shield" | "buckler" | "targe"
            | "crest_shield",
        ) => ("IncreasedLife7", "+(100-119) to maximum Life", 36),
        (Method::Mind, "boots" | "gloves" | "helmet" | "belt") => {
            ("IncreasedMana6", "+(65-79) to maximum Mana", 30)
        }
        (Method::Mind, "ring" | "amulet") => ("IncreasedMana7", "+(80-89) to maximum Mana", 36),
        _ => {
            return Ok(view.stop(
                "unsupported",
                "No verified Essence effect for this item class.",
            ));
        }
    };
    view.possible
        .retain(|m| m.id == id && m.effect == effect && m.kind == "prefix");
    if view.possible.is_empty() {
        if view.blocked_groups.contains(if method == Method::Body {
            "IncreasedLife"
        } else {
            "IncreasedMana"
        }) {
            return Ok(view.stop("unsupported", "The guaranteed modifier group is occupied."));
        }
        return Ok(view.stop(
            "unknown",
            "Check item level and the catalog for this guaranteed modifier.",
        ));
    }
    view.guaranteed_modifier = Some(id);
    view.modifier_required_level = level;
    Ok(view)
}
