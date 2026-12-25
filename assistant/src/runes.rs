//! Ordinary runes only. Preserve named sockets, native implicits and the
//! player's original item. Unknown or conflicting effects lock the item.
use crate::{
    catalog,
    item::{self, Item, Stats},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::LazyLock,
};

fn two_handed(kind: &str) -> bool {
    matches!(
        kind,
        "two_hand_sword"
            | "two_hand_mace"
            | "two_hand_axe"
            | "staff"
            | "warstaff"
            | "quarterstaff"
            | "bow"
            | "crossbow"
            | "talisman"
    )
}
fn category(kind: &str) -> Option<&'static str> {
    match kind {
        "body_armour" | "helmet" | "boots" | "gloves" | "shield" | "tower_shield"
        | "crest_shield" | "buckler" | "targe" | "focus" => Some("Armour"),
        "wand" | "staff" => Some("Wand or Staff"),
        "one_hand_sword" | "one_hand_mace" | "one_hand_axe" | "dagger" | "claw" | "flail"
        | "spear" => Some("Martial Weapon"),
        _ if two_handed(kind) => Some("Martial Weapon"),
        _ => None,
    }
}
pub fn kind(item: &Item, slot: &str) -> String {
    if item.kind.is_empty() && matches!(slot, "Boots" | "Gloves" | "Body Armour" | "Helmet") {
        return slot.to_ascii_lowercase().replace(' ', "_");
    }
    item.kind.clone()
}
#[derive(Debug, Clone)]
pub struct Rune {
    pub code: String,
    pub name: String,
    pub level: u32,
    pub effects: BTreeMap<String, Vec<String>>,
}
impl Rune {
    pub fn lines(&self, kind: &str) -> Option<&[String]> {
        let group = category(kind)?;
        self.effects
            .get(kind)
            .or_else(|| self.effects.get(group))
            .map(Vec::as_slice)
            .filter(|s| !s.is_empty())
    }
}
#[derive(Debug)]
pub struct Book {
    pub by_code: BTreeMap<String, Rune>,
    pub source: Value,
    special_sockets: BTreeSet<String>,
}
// The fork's src/Data/Bases/sword.lua marks these as jewelSocketLimit=1.
// Montante is ambiguous in copied text. Lock both variants. A refreshed
// catalog can identify additional special bases by their implicit.
fn jewel_bases() -> BTreeSet<String> {
    [
        "Montante",
        "Twilight Longsword",
        "Ornate Longsword",
        "Primordial Blade",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}
impl Book {
    pub fn offline() -> Self {
        let mut by_code = BTreeMap::new();
        for (family, element) in [
            ("Desert", "Fire"),
            ("Glacial", "Cold"),
            ("Storm", "Lightning"),
        ] {
            for (tier, n, level) in [
                ("Lesser ", 10, 1),
                ("", 14, 15),
                ("Greater ", 18, 30),
                ("Perfect ", 22, 50),
            ] {
                let name = format!("{tier}{family} Rune");
                let code = item::currency(&name).unwrap();
                let effects = BTreeMap::from([(
                    "Armour".into(),
                    vec![format!("+{n}% to {element} Resistance")],
                )]);
                by_code.insert(
                    code.clone(),
                    Rune {
                        code,
                        name,
                        level,
                        effects,
                    },
                );
            }
        }
        Self {
            by_code,
            special_sockets: jewel_bases(),
            source: json!({"source":"RePoE 1.0.0.5.3","fallback":"Offline resistance runes for armour only"}),
        }
    }
    pub fn open(home: &Path) -> Result<Self> {
        let Some(db) = catalog::open(home)? else {
            return Ok(Self::offline());
        };
        static ORDINARY: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"^(?:(?:Lesser|Greater|Perfect) )?(?:Desert|Glacial|Storm|Iron|Body|Mind|Rebirth|Inspiration|Stone|Robust|Adept|Resolve|Vision) Rune$").unwrap()
        });
        let mut by_code = BTreeMap::new();
        for r in catalog::lookup(&db, "augments", "Rune", 5000)? {
            let value = &r.record;
            if value["type_id"] != "Rune"
                || !ORDINARY.is_match(&r.name)
                || !value["limit"].is_null()
            {
                continue;
            }
            let code = item::currency(&r.name)?;
            let level = u32::try_from(value["required_level"].as_u64().unwrap_or(1))?;
            let mut effects = BTreeMap::new();
            for (label, data) in value["categories"]
                .as_object()
                .context("Missing rune categories")?
            {
                let key = if matches!(
                    label.as_str(),
                    "Armour" | "Martial Weapon" | "Wand or Staff"
                ) {
                    label.clone()
                } else {
                    label.to_ascii_lowercase().replace(' ', "_")
                };
                let lines: Vec<String> = data["stat_text"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(catalog::plain)
                    .filter(|s| !s.is_empty() && !s.contains(['\n', '\r', '{', '}']))
                    .collect();
                if !lines.is_empty() {
                    effects.insert(key, lines);
                }
            }
            by_code.insert(
                code.clone(),
                Rune {
                    code,
                    name: r.name,
                    level,
                    effects,
                },
            );
        }
        let source: String =
            db.query_row("SELECT data FROM records WHERE kind='source'", [], |r| {
                r.get(0)
            })?;
        let mut special_sockets = jewel_bases();
        let mut bases=db.prepare("SELECT DISTINCT name FROM records
            WHERE kind='base' AND name<>'' AND json_extract(data,'$.implicits') LIKE '%Bejewelled%'")?;
        for entry in bases.query_map([], |r| r.get::<_, String>(0))? {
            special_sockets.insert(entry?);
        }
        Ok(Self {
            by_code,
            special_sockets,
            source: serde_json::from_str(&source)?,
        })
    }
    pub fn get(&self, code: &str) -> Result<&Rune> {
        self.by_code
            .get(&item::currency(code)?)
            .context("Unknown or special augment. Use a full item copy.")
    }
    pub fn layout(&self, item: &Item, kind: &str) -> Sockets {
        let s = &item.sockets;
        let mut names = vec![];
        let mut found = 0;
        for header in &s.headers {
            if header.starts_with("Sockets:") {
                found += 1;
            } else if let Some((_, name)) = header.split_once(':') {
                names.push(name.trim().to_owned());
            }
        }
        let Some(n) = s.count.filter(|n| *n <= 6 && found <= 1) else {
            return Sockets::locked(names, "Unrecognized socket count");
        };
        if names.len() > n as usize {
            return Sockets::locked(names, "Inconsistent socket count");
        }
        names.resize(n as usize, "None".into());
        if item.item_level.is_none()
            && !item
                .raw
                .lines()
                .any(|s| s.trim().starts_with("Implicits: "))
        {
            return Sockets::locked(names, "Missing item level and implicit section");
        }
        if item.raw.contains("Bejewelled")
            || self.special_sockets.iter().any(|n| item.base.contains(n))
        {
            return Sockets::locked(
                names,
                "Special jewel socket or ambiguous base. Verify the exact variant in PoB2.",
            );
        }
        if category(kind).is_none() {
            return Sockets::locked(names, "Unsupported augment category");
        }
        if item.restricted("Mirrored") || item.restricted("Unidentified") {
            return Sockets::locked(names, "Restricted item");
        }
        let mut expected = vec![];
        for name in &names {
            if name == "None" {
                continue;
            }
            let Some(lines) = self
                .get(name)
                .ok()
                .filter(|r| r.name == *name)
                .and_then(|r| r.lines(kind))
            else {
                return Sockets::locked(names, "Unknown or unsupported occupied augment");
            };
            expected.extend_from_slice(lines);
        }
        let mut printed = marked(item);
        expected.sort();
        printed.sort();
        if s.occupied && expected.is_empty()
            || !printed.is_empty() && expected != printed
            || has_advanced_header(item)
        {
            return Sockets::locked(
                names,
                "Unidentified occupied sockets or inconsistent printed effects",
            );
        }
        let ordinary = if kind == "body_armour" || two_handed(kind) {
            2
        } else {
            1
        };
        let capacity = if item.corrupted()
            || item.rarity == "Unique"
            || item.raw.lines().any(|s| s.trim() == "Sanctified")
        {
            names.len()
        } else {
            ordinary.max(names.len())
        };
        Sockets {
            names,
            capacity,
            locked: None,
        }
    }

    /// The English parser strips all rune effects. Restore each printed effect
    /// once, or resolve the names once for PoB saves with no printed effects.
    pub fn rolls(&self, item: &Item, kind: &str) -> Stats {
        let mut out = item.stats.clone();
        let mut lines = marked(item);
        if lines.is_empty() && !has_advanced_header(item) {
            for name in self.layout(item, kind).names {
                if let Ok(r) = self.get(&name)
                    && let Some(effects) = r.lines(kind)
                {
                    lines.extend_from_slice(effects);
                }
            }
        }
        for line in lines {
            if let Some(stats) = item::values(&line) {
                for (key, value) in stats {
                    *out.entry(key).or_default() += value;
                }
            }
        }
        out
    }
    pub fn render(&self, item: &Item, kind: &str, names: &[String]) -> Result<Item> {
        let old = self.layout(item, kind);
        if old.names == names {
            return Ok(item.clone());
        }
        ensure!(old.locked.is_none(), "{}", old.locked.unwrap_or_default());
        ensure!(
            (old.names.len()..=old.capacity).contains(&names.len()),
            "Socket capacity exceeded"
        );
        let mut effects = vec![];
        for name in names.iter().filter(|s| *s != "None") {
            let rune = self.get(name)?;
            ensure!(rune.name == *name, "Use the canonical rune name");
            effects.extend_from_slice(rune.lines(kind).context("Incompatible augment")?);
        }
        let mut lines = item::without_sockets(&item.raw)
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut section = vec![format!("Sockets: {}", vec!["S"; names.len()].join(" "))];
        section.extend(names.iter().map(|n| format!("Rune: {n}")));
        if let Some(i) = lines
            .iter()
            .position(|s| s.trim().starts_with("Implicits: "))
        {
            let count = lines[i].trim()["Implicits: ".len()..].parse::<usize>()?;
            ensure!(count < lines.len() - i, "Invalid implicit count");
            section.push(format!("Implicits: {}", count + effects.len()));
            section.extend(effects.iter().map(|s| format!("{{enchant}}{{rune}}{s}")));
            lines.splice(i..=i, section);
        } else {
            let i = lines
                .iter()
                .position(|s| s.trim().starts_with("Item Level: "))
                .context("Missing item level")?;
            lines.splice(i..i, section);
            lines.extend(effects.iter().map(|s| format!("{s} (rune)")));
        }
        let result = Item::parse(&lines.join("\n"))?;
        let check = self.layout(&result, kind);
        ensure!(
            check.names == names && check.locked.is_none(),
            "The edited sockets failed validation"
        );
        Ok(result)
    }
}
fn has_advanced_header(item: &Item) -> bool {
    static HEADER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\{\s*(?:Rune|Soul Core|Augment|Socketed)\b[^}]*\}$").unwrap()
    });
    item.raw.lines().any(|s| HEADER.is_match(s.trim()))
}
fn marked(item: &Item) -> Vec<String> {
    item.sockets
        .effects
        .iter()
        .filter(|s| {
            !s.contains("Bonded:")
                && !["Rune:", "Soul Core:", "Augment:"]
                    .iter()
                    .any(|p| s.starts_with(p))
        })
        .map(|s| {
            item::rolled_line(s)
                .trim_end_matches(" (rune)")
                .trim()
                .to_owned()
        })
        .filter(|s| !s.is_empty())
        .collect()
}
#[derive(Debug, Serialize, Clone)]
pub struct Sockets {
    pub names: Vec<String>,
    pub capacity: usize,
    pub locked: Option<&'static str>,
}
impl Sockets {
    fn locked(names: Vec<String>, reason: &'static str) -> Self {
        Self {
            capacity: names.len(),
            names,
            locked: Some(reason),
        }
    }
}

pub struct Change<'a> {
    pub name: &'a str,
    pub socket: Option<usize>,
    pub replace: bool,
    pub add_socket: bool,
}
impl Change<'_> {
    pub fn render(
        &self,
        book: &Book,
        item: &Item,
        kind: &str,
        level: u32,
    ) -> Result<(Item, Value)> {
        let rune = book.get(self.name)?;
        ensure!(
            rune.lines(kind).is_some(),
            "Incompatible rune for this item"
        );
        ensure!(
            level >= rune.level,
            "{} requires level {}",
            rune.name,
            rune.level
        );
        let mut layout = book.layout(item, kind);
        ensure!(
            layout.locked.is_none(),
            "{}",
            layout.locked.unwrap_or_default()
        );
        ensure!(
            self.socket.is_some() || layout.names.len() <= 1,
            "Specify a one-based socket number"
        );
        let n = self.socket.unwrap_or(1);
        ensure!(
            n > 0 && n <= layout.capacity && n <= layout.names.len() + 1,
            "Choose a socket within the item's capacity"
        );
        if n > layout.names.len() {
            ensure!(
                self.add_socket,
                "Confirm a newly added socket with --add-socket"
            );
            layout.names.push("None".into());
        }
        let old = std::mem::replace(&mut layout.names[n - 1], rune.name.clone());
        let replaced = (old != "None" && old != rune.name).then_some(old);
        ensure!(
            replaced.is_none() || self.replace,
            "Confirm replacement of the occupied rune with --replace"
        );
        Ok((
            book.render(item, kind, &layout.names)?,
            json!({"socket":n,"replaced":replaced,"runes":layout.names,
            "rune_source":book.source,"balances_changed":false}),
        ))
    }
}
