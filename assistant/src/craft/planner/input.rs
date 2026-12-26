//! Parse one explicitly provided item. Never deserialize a saved calculation,
//! trust a tier index supplied by an export, or guess a missing affix block.
use super::{Item, Line, Modifier, Rarity, Side, alias, library, model::values, render};
use crate::{catalog, craft::pool, item};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn example(which: &str) -> &'static str {
    match which {
        "sword73" => include_str!("../../../fixtures/crafting/greatsword.json"),
        "sword82" => include_str!("../../../fixtures/crafting/greatsword-82.json"),
        "one-exalt" => include_str!("../../../fixtures/crafting/greatsword-one-exalt.json"),
        "normal" => {
            r#"{"base":"Rough Greaves","itemLevel":73,"rarity":"Normal","prefixes":{},"suffixes":{},"socket":"none"}"#
        }
        "rare" => {
            r#"{"base":"Rough Greaves","itemLevel":73,"rarity":"Rare","prefixes":{"mana":20,"life":96},"suffixes":{"fire":20},"socket":"empty"}"#
        }
        _ => {
            r#"{"version":1,"base":"Rough Greaves","itemLevel":73,"rarity":"Magic","prefixes":{"mana":20},"suffixes":{"fire":20},"socket":"none"}"#
        }
    }
}
pub fn guard_json(raw: &str) -> Result<Value> {
    ensure!(
        !raw.trim().is_empty() && raw.len() <= 65_536,
        "Paste one JSON item up to 64 KiB"
    );
    let v = crate::trade::strict_json(raw.trim_start_matches('\u{feff}').as_bytes())
        .context("Invalid JSON. Check quotes, duplicate keys and nesting.")?;
    fn check(v: &Value, depth: usize) -> Result<()> {
        ensure!(depth <= 12, "Item data is nested too deeply");
        match v {
            Value::Object(o) => {
                ensure!(o.len() <= 256, "Too many fields");
                for (k, v) in o {
                    ensure!(
                        k.len() <= 256 && !k.chars().any(char::is_control),
                        "Invalid field name"
                    );
                    check(v, depth + 1)?;
                }
            }
            Value::Array(a) => {
                ensure!(a.len() <= 256, "Too many entries");
                for v in a {
                    check(v, depth + 1)?;
                }
            }
            Value::String(s) => ensure!(
                s.len() <= 8192 && !s.contains('\0'),
                "Invalid or oversized text field"
            ),
            _ => (),
        }
        Ok(())
    }
    check(&v, 0)?;
    ensure!(
        v.is_object(),
        "Paste one item object, without an inventory or list"
    );
    Ok(v)
}
pub fn normal(name: &str, level: u32) -> Result<Item> {
    let spec = library()
        .bases
        .get(name)
        .context("Unknown or ambiguous base. Choose a standard equipment base.")?
        .clone();
    let mut restrictions: Vec<String> = spec
        .hidden
        .iter()
        .filter(|v| !v.display_only())
        .map(|v| format!("{} needs a separate effect review.", v.id))
        .collect();
    if spec
        .implicit_ids
        .iter()
        .any(|id| id == "ItemCanAlsoRollRingMods")
    {
        restrictions.push("This armour also rolls ring modifiers. The combined pool and dual quality need separate verification.".into());
    }
    if spec.implicit_ids.iter().any(|id| {
        matches!(
            id.as_str(),
            "AmuletImplicitPrefixSuffixAllowed7"
                | "AmuletImplicitPrefixSuffixAllowed8"
                | "AmuletImplicitPrefixSuffixAllowed9"
        )
    }) {
        restrictions.push("Possible variable base implicit. Verify the actual modifier limits and granted effects before crafting.".into());
    }
    if name.starts_with("[DNT") {
        restrictions.push(
            "This game data entry is marked as a placeholder or unused. Choose a released base."
                .into(),
        );
    }
    let item = Item {
        base: name.into(),
        item_level: level,
        rarity: Rarity::Normal,
        quality: 0,
        implicits: spec.implicits.clone(),
        sockets: vec!["empty".into(); fixed_sockets(&spec)],
        spec,
        enchants: vec![],
        affixes: vec![],
        restrictions,
    };
    item.validate()?;
    Ok(item)
}
fn fixed_sockets(b: &super::Base) -> usize {
    if b.implicit_ids
        .iter()
        .any(|id| id == "MaceImplicitHasXSockets")
        && b.implicits.iter().any(|v| v == "Has 3 Sockets")
    {
        3
    } else {
        0
    }
}
pub fn socket_limit(item: &Item) -> usize {
    let b = &item.spec;
    let fixed = fixed_sockets(b);
    if fixed > 0 {
        fixed
    } else if b
        .implicit_ids
        .iter()
        .any(|id| id == "SwordImplicitMaximumSockets1")
        || b.class == "Body Armour"
        || b.tags.iter().any(|t| t == "twohand")
    {
        2
    } else if matches!(b.class.as_str(), "Amulet" | "Belt" | "Ring" | "Quiver") {
        0
    } else {
        1
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct JsonItem {
    #[serde(default)]
    version: Option<u32>,
    base: String,
    item_level: u32,
    rarity: Rarity,
    prefixes: BTreeMap<String, Value>,
    suffixes: BTreeMap<String, Value>,
    #[serde(default)]
    quality: u32,
    socket: Option<String>,
    sockets: Option<Vec<String>>,
    implicits: Option<Vec<String>>,
    #[serde(default)]
    enchants: Vec<String>,
    #[serde(default)]
    corrupted: bool,
    #[serde(default = "yes")]
    identified: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    id: Option<String>,
    tier: Option<u32>,
    rolls: Option<Vec<f64>>,
    #[serde(default)]
    fractured: bool,
    #[serde(default)]
    marked: bool,
}

fn by_family(base: &str, side: Side, key: &str, v: Value) -> Result<Line> {
    let source = library();
    let family = alias(key);
    let line = if let Some(s) = v.as_str() {
        let tier = s
            .strip_prefix('T')
            .context("Expected a tier such as T1")?
            .parse::<u32>()?;
        Line::new(source.tier(base, family, tier)?, None)?
    } else if v.is_number() || v.is_array() {
        let rolls: Vec<f64> = if let Some(n) = v.as_f64() {
            vec![n]
        } else {
            serde_json::from_value(v)?
        };
        let mut candidates = source
            .pool(base)?
            .iter()
            .filter(|m| m.family == family && m.side == side && render(&m.effect, &rolls).is_ok());
        let Some(m) = candidates.next() else {
            bail!("No eligible {key} range matches those values")
        };
        ensure!(
            candidates.next().is_none(),
            "Multiple {key} tiers fit. Supply the modifier ID and rolls."
        );
        Line::new(m, Some(rolls))?
    } else {
        let d: Detail = serde_json::from_value(v)
            .context("Expected a number, tier, roll array or modifier details")?;
        let m = if let Some(id) = &d.id {
            source.modifier(base, id)?
        } else {
            source.tier(
                base,
                family,
                d.tier.context("Specify the modifier ID or tier")?,
            )?
        };
        ensure!(
            m.family == family && d.tier.is_none_or(|t| t == m.tier),
            "Modifier family, ID and tier disagree"
        );
        let mut line = Line::new(m, d.rolls)?;
        line.fractured = d.fractured;
        line.marked = d.marked;
        line
    };
    ensure!(line.modifier.side == side, "Wrong side for {key}");
    Ok(line)
}

pub fn read_item(raw: &str) -> Result<Item> {
    let mut v = guard_json(raw)?;
    if v.get("baseType").is_some() {
        return ggg(&v);
    }
    for key in [
        "account",
        "accountName",
        "inventory",
        "inventoryId",
        "owner",
        "listing",
        "character",
        "note",
        "username",
    ] {
        v.as_object_mut().unwrap().remove(key);
    }
    ensure!(
        !["version", "socket", "sockets", "implicits"]
            .iter()
            .any(|k| v.get(*k).is_some_and(Value::is_null)),
        "Null item fields are ambiguous"
    );
    let data: JsonItem =
        serde_json::from_value(v).map_err(|e| anyhow::anyhow!("Check the item schema. {e}"))?;
    ensure!(
        data.version.is_none_or(|v| v == 1),
        "Unsupported item schema version"
    );
    ensure!(
        data.identified && !data.corrupted,
        "Choose an identified, uncorrupted item"
    );
    let mut item = normal(&data.base, data.item_level)?;
    item.rarity = data.rarity;
    item.quality = data.quality;
    item.enchants = data.enchants;
    item.sockets = match (data.socket, data.sockets) {
        (Some(s), None) if s == "none" => vec![],
        (Some(s), None) => vec![s],
        (None, Some(a)) => a,
        _ => bail!("Supply one socket state, either socket or sockets"),
    };
    if let Some(lines) = data.implicits {
        item.implicits = lines;
    }
    for (side, entries) in [(Side::Prefix, data.prefixes), (Side::Suffix, data.suffixes)] {
        ensure!(
            entries.len() <= item.capacity(side),
            "Too many {}es for this base and rarity. Maximum {}.",
            side.label(),
            item.capacity(side)
        );
        for (k, v) in entries {
            item.affixes.push(by_family(&item.base, side, &k, v)?);
        }
    }
    finish(item)
}
fn finish(mut item: Item) -> Result<Item> {
    item.validate()?;
    if item.sockets.len() < fixed_sockets(&item.spec) {
        item.restrictions
            .push("This implicit requires three sockets. Verify all sockets and inserts.".into());
    }
    if item.sockets.len() > socket_limit(&item) {
        item.restrictions
            .push("Extra sockets require a verified exceptional base or special state.".into());
    }
    for socket in &item.sockets {
        if socket == "empty" {
            continue;
        }
        ensure!(
            library()
                .materials
                .values()
                .any(|(kind, name)| matches!(kind.as_str(), "Rune" | "Augment") && name == socket),
            "Unrecognised socket insert. Verify the augment name."
        );
        if super::recipe::socket_effect(&item, socket).is_none() {
            item.restrictions.push(format!(
                "Unverified augment effect on this class · {socket}"
            ));
        }
    }
    if !item.enchants.is_empty() {
        item.restrictions.push(
            "Enchantments may change crafting eligibility. Review the unmodelled lines.".into(),
        );
    }
    if item.implicits.len() != item.spec.implicits.len()
        || !item
            .spec
            .implicits
            .iter()
            .zip(&item.implicits)
            .all(|(m, r)| r == m || pool::matches(&m.to_lowercase(), &r.to_lowercase()))
    {
        item.restrictions
            .push("Implicit lines differ from this base. Review their source.".into());
    }
    if item.quality > 20 {
        item.restrictions
            .push("Exceptional quality needs an independent source check.".into());
    }
    Ok(item)
}

/// Link a complete observed line to its one generating modifier. A separated
/// pair that could also be one hybrid is refused unless a block boundary is known.
fn match_text<'a>(
    item: &'a Item,
    side: &str,
    text: &str,
) -> impl Iterator<Item = &'static Modifier> + 'a {
    let actual = text.to_lowercase();
    let side = side.to_owned();
    item.pool().iter().filter(move |m| {
        m.level <= item.item_level
            && (side.is_empty() || m.side.label().eq_ignore_ascii_case(&side))
            && pool::matches(&m.effect.to_lowercase(), &actual)
    })
}
fn from_blocks(
    item: &mut Item,
    parts: &[(String, String, bool, bool)],
    grouped: bool,
) -> Result<()> {
    ensure!(parts.len() <= 12, "Too many modifier lines");
    let mut i = 0;
    while i < parts.len() {
        let (side, text, fractured, marked) = &parts[i];
        let mut options = match_text(item, side, text)
            .map(|m| (m, 1, text.clone()))
            .collect::<Vec<_>>();
        if !grouped && i + 1 < parts.len() && side.is_empty() && parts[i + 1].0.is_empty() {
            let together = format!("{text}\n{}", parts[i + 1].1);
            options.extend(match_text(item, side, &together).map(|m| (m, 2, together.clone())));
        }
        if options.is_empty() {
            bail!(
                "Unrecognised or ineligible modifier · {text}. Supply the exact family, ID and rolls."
            )
        }
        ensure!(
            options.len() == 1,
            "Ambiguous grouping for {text}. Supply explicit family IDs or advanced item blocks."
        );
        let (m, count, observed) = options.pop().unwrap();
        let mut line = Line::new(m, Some(values(&observed)))?;
        line.fractured = *fractured;
        line.marked = *marked;
        item.affixes.push(line);
        i += count;
    }
    Ok(())
}

fn descriptors(v: &Value, key: &str) -> Result<Vec<String>> {
    v[key]
        .as_array()
        .context("Expected an array of modifier lines")?
        .iter()
        .map(|m| {
            let text = m
                .as_str()
                .or_else(|| m["description"].as_str())
                .context("Missing modifier description")?;
            ensure!(
                !text.trim().is_empty() && text.len() <= 1024,
                "Invalid modifier text"
            );
            Ok(catalog::plain(&text.replace('\r', "")).trim().to_owned())
        })
        .collect()
}
fn inactive(v: &Value) -> bool {
    v == false
        || v.as_array().is_some_and(Vec::is_empty)
        || v.as_object().is_some_and(|o| o.is_empty())
}
fn ggg(v: &Value) -> Result<Item> {
    // Named Item adapter. Copy only fields used to validate this item.
    ensure!(v["identified"] == true, "Identify the item before planning");
    for (field, raw) in v.as_object().unwrap() {
        match field.as_str() {
            "id"
            | "verified"
            | "w"
            | "h"
            | "icon"
            | "league"
            | "name"
            | "typeLine"
            | "baseType"
            | "ilvl"
            | "rarity"
            | "identified"
            | "quality"
            | "properties"
            | "additionalProperties"
            | "requirements"
            | "explicitMods"
            | "implicitMods"
            | "enchantMods"
            | "sockets"
            | "socketedItems"
            | "runeMods"
            | "frameType"
            | "frameTypeId"
            | "fractured"
            | "desecrated"
            | "note"
            | "forum_note"
            | "account"
            | "accountName"
            | "inventory"
            | "inventoryId"
            | "character"
            | "username"
            | "listing"
            | "x"
            | "y"
            | "realm"
            | "descrText"
            | "flavourText"
            | "flavourTextNote"
            | "cosmeticMods"
            | "extended"
            | "price"
            | "socketedIn" => (),
            _ if inactive(raw) => (),
            _ => bail!(
                "Unsupported GGG field or special state · {field}. Verify this item before spending."
            ),
        }
    }
    let level = usize::try_from(v["ilvl"].as_u64().context("Missing item level")?)?;
    let mut item = normal(
        v["baseType"].as_str().context("Missing GGG baseType")?,
        u32::try_from(level)?,
    )?;
    item.rarity = serde_json::from_value(v["rarity"].clone())
        .context("Supply Normal, Magic or Rare rarity")?;
    let rarity = serde_json::to_value(item.rarity)?;
    ensure!(
        v.get("frameType")
            .is_none_or(|f| f.as_u64() == Some(item.rarity as u64))
            && v.get("frameTypeId").is_none_or(|f| f == &rarity),
        "Inconsistent item rarity"
    );
    let mut quality = v
        .get("quality")
        .map(|q| q.as_u64().context("Invalid quality"))
        .transpose()?;
    if let Some(props) = v.get("properties") {
        for p in props.as_array().context("Invalid item properties")? {
            let name = catalog::plain(p["name"].as_str().context("Invalid property")?);
            if name.starts_with("Quality") {
                ensure!(
                    name == "Quality",
                    "Catalyst and special quality effects need review"
                );
                let n = p["values"][0][0]
                    .as_str()
                    .context("Quality value is missing")?
                    .trim_matches(['+', '%'])
                    .parse::<u64>()?;
                ensure!(quality.is_none_or(|v| v == n), "Conflicting quality values");
                quality = Some(n)
            }
        }
    }
    item.quality = u32::try_from(quality.unwrap_or(0))?;
    if v.get("implicitMods").is_some() {
        item.implicits = descriptors(v, "implicitMods")?;
    } else {
        ensure!(
            item.implicits.is_empty(),
            "Missing native implicit modifiers. Review the export."
        );
    }
    if v.get("enchantMods").is_some() {
        item.enchants = descriptors(v, "enchantMods")?;
    }
    item.sockets.clear(); // Replace assumed empty sockets with the exported state.
    if let Some(slots) = v.get("sockets") {
        for slot in slots.as_array().context("Invalid socket list")? {
            ensure!(
                slot.is_object() && slot.get("type").is_none_or(|t| t == "rune"),
                "Unsupported socket type"
            );
            item.sockets.push("empty".into());
        }
    }
    if let Some(inserts) = v.get("socketedItems") {
        for insert in inserts.as_array().context("Invalid insert list")? {
            let name = insert["baseType"]
                .as_str()
                .context("Unresolved insert name")?;
            if let Some(n) = insert.get("socket") {
                let i = usize::try_from(n.as_u64().context("Invalid insert position")?)?;
                ensure!(
                    item.sockets.get(i).is_some_and(|s| s == "empty"),
                    "Ambiguous insert position"
                );
                item.sockets[i] = name.into();
            } else if let Some(empty) = item.sockets.iter_mut().find(|s| *s == "empty") {
                *empty = name.into()
            } else {
                item.sockets.push(name.into());
            }
        }
    }
    if v.get("runeMods").is_some_and(|v| !inactive(v)) {
        let mods = descriptors(v, "runeMods")?;
        ensure!(
            item.sockets.iter().any(|s| s != "empty"),
            "An augment effect has no identified insert"
        );
        let mut expected: Vec<&str> = item
            .sockets
            .iter()
            .filter_map(|s| super::recipe::socket_effect(&item, s))
            .collect();
        if !expected.is_empty() {
            expected.sort_unstable();
            let mut observed = mods.iter().map(|x| x.as_str()).collect::<Vec<_>>();
            observed.sort_unstable();
            ensure!(
                observed == expected,
                "Unverified rune values. Check the inserts and their individual effects."
            );
        }
    }
    let mut blocks = vec![];
    if let Some(mods) = v.get("explicitMods") {
        for (m, text) in mods
            .as_array()
            .context("Invalid explicit modifiers")?
            .iter()
            .zip(descriptors(v, "explicitMods")?)
        {
            if let Some(o) = m.as_object() {
                ensure!(
                    o.keys()
                        .all(|k| matches!(k.as_str(), "description" | "flags")),
                    "Unsupported modifier metadata"
                );
            }
            if let Some(flags) = m.get("flags") {
                ensure!(
                    flags.as_object().is_some_and(|o| o
                        .iter()
                        .all(|(k, f)| matches!(k.as_str(), "fractured" | "desecrated")
                            && f.is_boolean())),
                    "Unverified modifier flags"
                );
            }
            blocks.push((
                String::new(),
                text,
                m["flags"]["fractured"] == true,
                m["flags"]["desecrated"] == true,
            ));
        }
    } else {
        ensure!(
            item.rarity == Rarity::Normal,
            "Missing explicit modifier list. Supply all prefix and suffix blocks."
        );
    }
    from_blocks(&mut item, &blocks, true)?;
    ensure!(
        v.get("fractured").is_none_or(|f| f == item.fractured())
            && v.get("desecrated").is_none_or(|f| f == item.marked()),
        "Confirm which exact modifier carries the fracture or mark"
    );
    finish(item)
}

/// Adapter for an existing read-only loot or PoB copy. It never writes to the
/// history, clipboard or saved character. Ambiguous copies stay in the editor.
pub fn item_from_copy(raw: &str) -> Result<Item> {
    ensure!(raw.len() <= 65_536, "This copy is too large");
    let copy = item::Item::parse(raw)?;
    ensure!(
        !copy.special && copy.restricted.is_empty(),
        "Unidentified, restricted or special copy. Use explicit item JSON for supported special states."
    );
    let lib = library();
    let mut base = copy.base.as_str();
    if !lib.bases.contains_key(base) && copy.rarity == "Magic" {
        let text = format!(" {} ", base.to_lowercase());
        let mut candidates = lib
            .bases
            .keys()
            .filter(|n| text.contains(&format!(" {} ", n.to_lowercase())));
        base = candidates
            .next()
            .context("Unresolved Magic base. Use exact item JSON.")?;
        ensure!(
            candidates.next().is_none(),
            "Multiple base names match this Magic copy"
        );
    }
    let mut item = normal(
        base,
        copy.item_level
            .context("Missing item level. A character requirement is not the item level.")?,
    )?;
    item.rarity = serde_json::from_value(json!(copy.rarity))
        .context("Use Normal, Magic or Rare equipment")?;
    item.quality = copy.quality;
    item.implicits = copy
        .rolls
        .iter()
        .filter(|r| r.implicit)
        .map(|r| r.line.clone())
        .collect();
    let count = copy.sockets.count.context("Unresolved socket count")? as usize;
    ensure!(count <= 6, "Invalid socket count");
    item.sockets.clear();
    for line in &copy.sockets.headers {
        if !line.starts_with("Sockets:")
            && let Some((_, name)) = line.split_once(": ")
        {
            item.sockets.push(if name == "None" {
                "empty".into()
            } else {
                name.into()
            });
        }
    }
    ensure!(
        item.sockets.len() <= count
            && (!copy.sockets.occupied || item.sockets.iter().any(|v| v != "empty")),
        "Confirm socket contents in item JSON"
    );
    item.sockets.resize(count, "empty".into());
    let blocks = pool::blocks(&copy)
        .into_iter()
        .map(|(side, text)| (side.into(), text, false, false))
        .collect::<Vec<_>>();
    ensure!(
        item.rarity == Rarity::Normal || !blocks.is_empty(),
        "Missing explicit lines. Verify even an empty modifier list in JSON."
    );
    ensure!(
        !raw.lines().any(|l| l.starts_with("Prefix:")
            || l.starts_with("Suffix:")
            || l.ends_with(" (enchant)")),
        "Reconcile PoB templates or enchantments in item JSON"
    );
    from_blocks(&mut item, &blocks, !copy.markers.is_empty())?;
    finish(item)
}
