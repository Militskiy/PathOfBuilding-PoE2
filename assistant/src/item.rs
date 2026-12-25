//! English item copies and PoB text. Keep raw text for PoB, score displayed rolls only.
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::LazyLock};

macro_rules! rx {
    ($s:literal) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("item expression"));
        &*RE
    }};
}

pub type Stats = BTreeMap<String, f64>;
#[derive(Deserialize)]
struct Dictionary {
    fields: Vec<(String, String)>,
    patterns: Vec<(String, String)>,
    fixed: BTreeMap<String, (String, f64)>,
    utility: String,
    slots: BTreeMap<String, Vec<String>>,
    currencies: BTreeMap<String, String>,
}
static DATA: LazyLock<Dictionary> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/items.json")).unwrap());
static PATTERNS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    DATA.fields
        .iter()
        .chain(&DATA.patterns)
        .map(|(key, pattern)| {
            (
                key.as_str(),
                Regex::new(&format!(r"(?i)^(?:{pattern})$")).unwrap(),
            )
        })
        .collect()
});
static UTILITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i)^(?:{})$", DATA.utility)).unwrap());

pub fn hash(raw: &str) -> String {
    hex::encode(Sha256::digest(raw.as_bytes()))
}
pub fn fingerprint(raw: &str) -> String {
    hash(
        &raw.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
pub fn currency(name: &str) -> Result<String> {
    let name = name.trim().replace('’', "'").to_ascii_lowercase();
    match name.as_str() {
        "divine" | "divine-orb" => return Ok("div".into()),
        "exalted" | "exalted-orb" => return Ok("ex".into()),
        "chaos-orb" => return Ok("chaos".into()),
        _ => {}
    }
    for (title, code) in &DATA.currencies {
        if title.eq_ignore_ascii_case(&name) {
            return Ok(code.clone());
        }
    }
    let code = rx!(r"[\s_]+").replace_all(&name, "-").replace('\'', "");
    ensure!(
        rx!(r"^[a-z][a-z0-9-]{0,80}$").is_match(&code),
        "Invalid currency name"
    );
    Ok(code)
}
pub fn currencies() -> &'static BTreeMap<String, String> {
    &DATA.currencies
}
pub fn class(label: &str, base: &str) -> String {
    let key = label
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_lowercase)
        .collect::<String>()
        .replace("handed", "hand");
    let key = match key.as_str() {
        "staves" => "staff",
        "warstaves" => "warstaff",
        "quarterstaves" => "quarterstaff",
        "foci" => "focus",
        "utilityflask" | "utilityflasks" => "charm",
        "bodyarmours" => "bodyarmour",
        "jewel" | "jewels" | "abyssjewels" => return "jewel".into(),
        k => k,
    };
    for name in DATA.slots.keys() {
        let squashed = name.replace('_', "");
        if squashed == key || key.strip_suffix('s') == Some(&squashed) {
            return name.clone();
        }
    }
    let simple = base
        .split(" of ")
        .next()
        .unwrap_or(base)
        .to_ascii_lowercase();
    for end in [
        "ring",
        "amulet",
        "belt",
        "boots",
        "greaves",
        "gloves",
        "mitts",
        "helmet",
        "life flask",
        "mana flask",
        "charm",
        "sceptre",
        "dagger",
        "shank",
        "spear",
        "staff",
        "wand",
        "quarterstaff",
        "quiver",
        "greatsword",
        "bow",
        "shield",
        "jewel",
    ] {
        if simple.ends_with(&format!(" {end}")) || simple == end {
            return match end {
                "greaves" => "boots",
                "shank" => "dagger",
                "mitts" => "gloves",
                "greatsword" => "two_hand_sword",
                name => name,
            }
            .replace(' ', "_");
        }
    }
    String::new()
}
pub fn kinds() -> impl Iterator<Item = &'static String> {
    DATA.slots.keys()
}
pub fn field(key: &str) -> bool {
    key == "flat_physical" || DATA.fields.iter().any(|(name, _)| name == key)
}
pub fn slots(kind: &str) -> &'static [String] {
    DATA.slots.get(kind).map(Vec::as_slice).unwrap_or_default()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Requirements {
    pub level: u32,
    pub strength: u32,
    pub dexterity: u32,
    pub intelligence: u32,
}
impl Requirements {
    pub fn fields(&self) -> [(&'static str, u32); 4] {
        [
            ("level", self.level),
            ("strength", self.strength),
            ("dexterity", self.dexterity),
            ("intelligence", self.intelligence),
        ]
    }
    pub fn parse(raw: &str) -> Self {
        let mut req = Self::default();
        for line in raw.lines().map(str::trim) {
            if let Some(c) = rx!(r"^(?:LevelReq: |Level: |Requires:? Level )(\d+)").captures(line) {
                req.level = req.level.max(c[1].parse().unwrap_or(u32::MAX));
            }
            let mut add = |key: &str, val: &str| {
                let p = match key {
                    "Str" => &mut req.strength,
                    "Dex" => &mut req.dexterity,
                    _ => &mut req.intelligence,
                };
                *p = (*p).max(val.parse().unwrap_or(u32::MAX));
            };
            if line.starts_with("Requires ") || line.starts_with("Requires:") {
                for c in rx!(r"(\d+)(?: \(augmented\))? (Str|Dex|Int)\b").captures_iter(line) {
                    add(&c[2], &c[1]);
                }
            }
            if let Some(c) =
                rx!(r"^(Str|Dex|Int)(?:Req)?: (\d+)(?: \(augmented\))?$").captures(line)
            {
                add(&c[1], &c[2]);
            }
        }
        req
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Roll {
    pub line: String,
    pub implicit: bool,
    pub values: Option<Stats>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Salvage {
    pub quality: u32,
    pub sockets: Option<u32>,
    pub occupied: bool,
    #[serde(rename = "yield")]
    pub materials: Option<u32>,
    pub advice: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Sockets {
    pub count: Option<u32>,
    pub occupied: bool,
    pub effects: Vec<String>,
    pub headers: Vec<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Openings {
    pub prefixes: Option<u8>,
    pub suffixes: Option<u8>,
    pub total: Option<u8>,
    pub estimated: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub raw: String,
    pub name: String,
    pub base: String,
    pub rarity: String,
    pub class: String,
    pub kind: String,
    pub item_level: Option<u32>,
    pub requirements: Requirements,
    pub quality: u32,
    pub sockets: Sockets,
    pub variant: Option<String>,
    pub restricted: Vec<String>,
    pub markers: Vec<String>,
    pub rolls: Vec<Roll>,
    pub stats: Stats,
    pub openings: Openings,
    pub special: bool,
}
impl Item {
    pub fn id(&self) -> String {
        fingerprint(&self.raw)
    }
    pub fn stat(&self, key: &str) -> f64 {
        self.stats.get(key).copied().unwrap_or_default()
    }
    pub fn salvage_info(&self) -> Option<Salvage> {
        self.salvage().then(|| Salvage {
            quality: self.quality,
            sockets: if self.sockets.occupied && self.sockets.count == Some(0) {
                None
            } else {
                self.sockets.count
            },
            occupied: self.sockets.occupied,
            materials: None,
            advice: "Check the salvage bench before disposal.".into(),
        })
    }
    pub fn salvage(&self) -> bool {
        self.quality > 0 || self.sockets.occupied || self.sockets.count != Some(0)
    }
    pub fn restricted(&self, label: &str) -> bool {
        self.restricted.iter().any(|v| v == label)
    }
    pub fn corrupted(&self) -> bool {
        self.restricted("Corrupted")
    }
    pub fn potential(&self) -> Option<&'static str> {
        if self
            .rolls
            .iter()
            .any(|r| rx!(r"(?i)^\+\d+.*\bto (?:the )?level of .*skill").is_match(&r.line))
        {
            return Some("Skill levels");
        }
        if self.stat("speed") >= 25. {
            return Some("High movement speed");
        }
        if self.stat("spirit") >= 30. {
            return Some("Spirit roll");
        }
        let res: f64 = ["fire", "cold", "lightning", "chaos"]
            .iter()
            .map(|k| self.stat(k))
            .sum();
        if res >= 65. || (res >= 40. && self.stat("life") >= 60.) {
            return Some("Strong resistance combination");
        }
        let tiers: Vec<u32> = self
            .markers
            .iter()
            .filter_map(|s| rx!(r"Tier: (\d+)").captures(s)?[1].parse().ok())
            .collect();
        if tiers.contains(&1) || tiers.iter().filter(|t| **t <= 2).count() >= 2 {
            return Some("High-tier affixes");
        }
        if self.item_level >= Some(82) && matches!(self.rarity.as_str(), "Normal" | "Magic") {
            return Some("High-level crafting base");
        }
        None
    }
    pub fn parse(input: &str) -> Result<Self> {
        ensure!(
            input.len() <= 32768 && !input.contains('\0'),
            "Invalid item size"
        );
        let text = input
            .trim_start_matches('\u{feff}')
            .trim()
            .replace('\r', "");
        let lines: Vec<_> = text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let ri = lines
            .iter()
            .position(|s| s.starts_with("Rarity: "))
            .context("Supply English item text with its Rarity line")?;
        ensure!(
            lines[ri + 1..].iter().all(|l| !l.starts_with("Rarity: ")),
            "Expected a single item"
        );
        let rarity = match lines[ri][8..].trim().to_ascii_lowercase().as_str() {
            "normal" => "Normal",
            "magic" => "Magic",
            "rare" => "Rare",
            "unique" => "Unique",
            "relic" => "Unique",
            _ => anyhow::bail!("Unsupported item rarity"),
        };
        let named = matches!(rarity, "Rare" | "Unique") && !lines.contains(&"Unidentified");
        let start = ri + if named { 3 } else { 2 };
        let names = lines
            .get(ri + 1..start)
            .context("Missing item name or base")?;
        ensure!(
            names.iter().all(|s| s.len() <= 240
                && !s.starts_with("---")
                && !s.contains(':')
                && !s.chars().any(char::is_control)),
            "Invalid item name or base"
        );
        let base = rx!(r"\s*\(.*?\)$")
            .replace(names.last().unwrap(), "")
            .trim()
            .to_owned();
        ensure!(!base.is_empty(), "Missing base type");
        let label = lines
            .iter()
            .find_map(|s| s.strip_prefix("Item Class: "))
            .unwrap_or_default();
        let mut item = Self {
            raw: text.clone(),
            class: label.to_owned(),
            kind: class(label, &base),
            name: names[0].to_owned(),
            base,
            rarity: rarity.to_owned(),
            requirements: Requirements::parse(&text),
            restricted: ["Corrupted", "Mirrored", "Unidentified"]
                .into_iter()
                .filter(|r| lines.contains(r))
                .map(str::to_owned)
                .collect(),
            special: rx!(
                r"(?i)\b(?:fractured|desecrated|sanctified|synthesised|split|crafted)\b(?:[^:]|$)"
            )
            .is_match(&text),
            ..Self::default()
        };
        if item.rarity == "Unique" {
            let declared: Vec<_> = lines
                .iter()
                .filter_map(|s| s.strip_prefix("Variant: "))
                .collect();
            let selected = lines
                .iter()
                .find_map(|s| s.strip_prefix("Selected Variant: "));
            item.variant = match selected {
                Some(n) => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .and_then(|i| declared.get(i))
                    .map(|s| s.to_string()),
                None if declared.len() > 1 => None,
                None => Some(
                    declared
                        .first()
                        .copied()
                        .unwrap_or(if item.name.starts_with("Foulborn ") {
                            "Foulborn"
                        } else {
                            "default"
                        })
                        .to_owned(),
                ),
            };
        }
        let (clean, sockets) = strip_sockets(&text);
        item.sockets = sockets;
        let mut implicit = 0usize;
        let mut section = false;
        for l in clean
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .skip(start)
        {
            if let Some(val) = l.strip_prefix("Item Level: ") {
                ensure!(item.item_level.is_none(), "Repeated item level");
                let n = val.parse().context("Invalid item level")?;
                ensure!((1..=100).contains(&n), "Invalid item level");
                item.item_level = Some(n);
            }
            if let Some(c) = rx!(r"^Quality(?: \([^)]+\))?: *\+?(\d+)").captures(l) {
                item.quality = c[1].parse().context("Invalid quality")?;
            }
            if let Some(val) = l.strip_prefix("Implicits: ") {
                implicit = val.parse().context("Invalid implicit count")?
            }

            if l.starts_with("{ Prefix") || l.starts_with("{ Suffix") {
                item.markers.push(l.to_owned());
            }
            if l.starts_with("{ ") || l.starts_with("---") {
                section = l.starts_with("{ Implicit") || l.starts_with("{ Enchant");
                continue;
            }
            if l.starts_with("Requires ") || item.restricted(l) {
                continue;
            }
            let mut line = rolled_line(l);
            if line.is_empty() || line.contains(':') {
                continue;
            }
            let native = implicit > 0
                || section
                || line.ends_with(" (implicit)")
                || line.ends_with(" (enchant)");
            implicit = implicit.saturating_sub(1);
            line = rx!(r" \((implicit|rune|enchant|crafted)\)$")
                .replace(&line, "")
                .into_owned();
            let values =
                if l.to_ascii_lowercase().contains("{variant:") || interval().is_match(&line) {
                    None
                } else {
                    values(&line)
                };
            if let Some(map) = values.as_ref() {
                for (k, v) in map {
                    *item.stats.entry(k.clone()).or_default() += v;
                }
            }
            item.rolls.push(Roll {
                line,
                implicit: native,
                values,
            });
        }
        item.openings = estimate_openings(&item);
        Ok(item)
    }
}
fn estimate_openings(item: &Item) -> Openings {
    if item.special || !item.restricted.is_empty() || item.rarity == "Unique" {
        return Openings::default();
    }
    let per = if item.rarity == "Magic" {
        1
    } else if matches!(
        item.kind.as_str(),
        "jewel" | "life_flask" | "mana_flask" | "charm"
    ) {
        2
    } else {
        3
    };
    let n = item.rolls.iter().filter(|r| !r.implicit).count();
    if !item.markers.is_empty() {
        let p = item
            .markers
            .iter()
            .filter(|r| r.starts_with("{ Prefix"))
            .count();
        let s = item.markers.len() - p;
        if p > per || s > per {
            return Openings::default();
        }
        return Openings {
            prefixes: Some((per - p) as u8),
            suffixes: Some((per - s) as u8),
            total: Some((2 * per - p - s) as u8),
            estimated: true,
        };
    }
    if item.rarity == "Normal" {
        return Openings {
            prefixes: Some(per as u8),
            suffixes: Some(per as u8),
            total: Some((2 * per) as u8),
            estimated: true,
        };
    }
    if n == 0 || n > 2 * per {
        return Openings::default();
    }
    Openings {
        total: Some((per * 2 - n) as u8),
        estimated: true,
        ..Openings::default()
    }
}

fn interval() -> &'static Regex {
    rx!(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)")
}
pub fn rolled_line(raw: &str) -> String {
    let bare = rx!(r"^(?:\{[^}]+\})+").replace(raw, "");
    if !bare.contains('(') {
        return bare.trim().into();
    }
    let displayed = rx!(r"(\d)\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)").replace_all(bare.trim(), "$1");
    if let Some(f) = rx!(r"\{range:([0-9.]+)\}")
        .captures(raw)
        .and_then(|c| c[1].parse::<f64>().ok())
        .filter(|f| (0.0..=1.0).contains(f))
        && interval().find_iter(&displayed).count() == 1
        && let Some(c) = interval().captures(&displayed)
        && let (Ok(a), Ok(b)) = (c[1].parse::<f64>(), c[2].parse::<f64>())
    {
        let places = |s: &str| s.split_once('.').map_or(0, |(_, n)| n.len().min(8));
        let precision = places(&c[1]).max(places(&c[2]));
        return interval()
            .replace(&displayed, format!("{:.*}", precision, a + (b - a) * f))
            .into_owned();
    }
    displayed.into_owned()
}
pub fn values(line: &str) -> Option<Stats> {
    if let Some((key, v)) = DATA.fixed.get(&line.to_ascii_lowercase()) {
        return Some(BTreeMap::from([(key.clone(), *v)]));
    }
    let repeated = |keys: [&str; 3], n: f64| keys.into_iter().map(|k| (k.to_owned(), n)).collect();
    if let Some(c) = rx!(r"(?i)^([+-]\d+)% to all Elemental Resistances$").captures(line) {
        return Some(repeated(["fire", "cold", "lightning"], c[1].parse().ok()?));
    }
    if let Some(c) = rx!(r"(?i)^\+(\d+) to all Attributes$").captures(line) {
        return Some(repeated(
            ["strength", "dexterity", "intelligence"],
            c[1].parse().ok()?,
        ));
    }
    for (key, pattern) in [
        (
            "flat_physical",
            rx!(r"(?i)^Adds (\d+) to (\d+) Physical Damage(?: to Attacks)?$"),
        ),
        (
            "flat_elemental",
            rx!(r"(?i)^Adds (\d+) to (\d+) (?:Fire|Cold|Lightning) Damage(?: to Attacks)?$"),
        ),
        (
            "ally_flat",
            rx!(r"(?i)^Allies in your Presence deal (\d+) to (\d+) added Attack \w+ Damage$"),
        ),
    ] {
        if let Some(c) = pattern.captures(line) {
            let val = (c[1].parse::<u32>().ok()? as f64 + c[2].parse::<u32>().ok()? as f64) / 2.;
            return Some(BTreeMap::from([(key.to_owned(), val)]));
        }
    }
    for (key, pattern) in PATTERNS.iter() {
        if let Some(c) = pattern.captures(line) {
            let val = c[1].parse::<f64>().ok()?;
            if !val.is_finite() || val.abs() > 1e9 {
                return None;
            }
            return Some(BTreeMap::from([((*key).to_owned(), val)]));
        }
    }
    UTILITY.is_match(line).then(BTreeMap::new)
}

/// Strip only augment effects, correcting PoB's implicit count when a rune occupied an implicit line.
pub fn strip_sockets(raw: &str) -> (String, Sockets) {
    let mut sockets = Sockets {
        count: Some(0),
        ..Sockets::default()
    };
    let mut kept = Vec::new();
    let (mut index, mut remaining, mut count, mut section) = (0, 0usize, 0usize, false);
    for original in raw.lines() {
        let l = original.trim();
        if let Some(val) = l.strip_prefix("Sockets:") {
            let val = val.trim();
            sockets.count = if matches!(val, "" | "None" | "0") {
                Some(0)
            } else if val.contains('S') && val.chars().all(|ch| matches!(ch, 'S' | ' ' | '-')) {
                Some(val.matches('S').count() as u32)
            } else {
                val.parse().ok()
            };
            sockets.headers.push(l.into());
            continue;
        }
        if ["Rune:", "Soul Core:", "Augment:"]
            .iter()
            .any(|s| l.starts_with(s))
        {
            sockets.headers.push(l.into());
            if !matches!(l.split_once(':').unwrap().1.trim(), "None" | "") {
                sockets.occupied = true;
                sockets.effects.push(l.to_owned())
            }
            continue;
        }
        if let Some(val) = l.strip_prefix("Implicits: ") {
            index = kept.len();
            count = val.parse().unwrap_or(0);
            remaining = count;
            kept.push(original.to_owned());
            continue;
        }
        if rx!(r"(?i)^\{\s*(?:Rune|Soul Core|Augment|Socketed)\b[^}]*\}$").is_match(l) {
            section = true;
            sockets.occupied = true;
            continue;
        }
        if l.starts_with("---") || l.starts_with("{ ") {
            section = false
        }
        let remove = section
            || rx!(r"(?i)\{(?:rune|soulcore|augment)\}|\((?:rune|soul core|augment|socketed)\)$")
                .is_match(l);
        if remaining > 0 && !l.is_empty() && !l.starts_with("---") && !l.starts_with("{ ") {
            remaining -= 1;
            if remove {
                count -= 1;
                kept[index] = format!("Implicits: {count}");
            }
        }
        if remove {
            sockets.occupied = true;
            sockets.effects.push(l.to_owned())
        } else {
            kept.push(original.to_owned())
        }
    }
    if sockets.occupied && sockets.count == Some(0) {
        sockets.count = None
    }
    (kept.join("\n"), sockets)
}
pub fn without_sockets(raw: &str) -> String {
    strip_sockets(raw).0
}
