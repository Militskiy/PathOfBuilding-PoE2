//! Validate an official response before handing the inner PoE2 build to Lua.
use super::{Failure, Result};
use crate::{item::hash, trade};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Member {
    pub account: String,
    pub id: String,
    pub name: String,
    pub league: String,
    pub realm: String,
    pub class: String,
    pub level: u32,
}
pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn label(text: &str) -> bool {
    !text.is_empty()
        && text.trim() == text
        && text.len() <= 256
        && !text.chars().any(char::is_control)
        && !matches!(text, "." | "..")
}
// Diagnostics contain schema labels and one-based positions only. Never
// interpolate response values, dynamic object keys, account or item IDs.
fn invalid(field: &'static str) -> Failure {
    Failure::CharacterField { entry: None, field }
}
fn entry(section: &'static str, index: usize) -> impl Fn(Failure) -> Failure {
    move |err| match err {
        Failure::CharacterField { field, .. } => Failure::CharacterField {
            entry: Some((section, index + 1)),
            field,
        },
        other => other,
    }
}
fn field<'a>(item: &'a Value, key: &'static str) -> Result<&'a str> {
    item.get(key)
        .and_then(Value::as_str)
        .filter(|s| label(s))
        .ok_or_else(|| invalid(key))
}
fn number(item: &Value, key: &'static str) -> Result<u32> {
    item.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| invalid(key))
}
impl Member {
    pub fn parse(account: &str, raw: &Value) -> Result<Self> {
        if ["deleted", "expired"]
            .iter()
            .any(|k| raw.get(k).is_some_and(|v| v != false))
            || raw.get("inventory").is_some()
        {
            return Err(Failure::Identity);
        }
        let id = field(raw, "id")?;
        if !valid_id(id) {
            return Err(Failure::Identity);
        }
        let member = Self {
            account: account.to_owned(),
            id: hash(&id.to_ascii_lowercase()),
            name: field(raw, "name")?.into(),
            league: field(raw, "league")?.into(),
            realm: field(raw, "realm")?.into(),
            class: field(raw, "class")?.into(),
            level: number(raw, "level")?,
        };
        member.validate()?;
        Ok(member)
    }
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.id)
            || !valid_id(&self.account)
            || !label(&self.name)
            || self.name.contains(['\\', '/'])
            || trade::league(&self.league).is_err()
            || !label(&self.class)
            || !matches!(self.realm.as_str(), "poe2" | "pc" | "xbox" | "sony")
            || !(1..=100).contains(&self.level)
        {
            return Err(Failure::Identity);
        }
        Ok(())
    }
    pub fn same(&self, other: &Self) -> bool {
        self.account == other.account
            && self.id == other.id
            && self.realm == other.realm
            && self.league == other.league
            && self.name == other.name
    }
    pub fn display(&self) -> String {
        format!(
            "{} · {} · {} · Lv {}",
            self.name, self.league, self.class, self.level
        )
    }
}
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Roster {
    pub members: Vec<Member>,
    pub excluded: usize,
}
impl Roster {
    pub fn parse(account: &str, raw: &Value) -> Result<Self> {
        let list = raw
            .get("characters")
            .and_then(Value::as_array)
            .filter(|a| a.len() <= 2048)
            .ok_or(Failure::Invalid)?;
        let mut out = Self::default();
        let mut unique = BTreeSet::new();
        for row in list {
            if row["deleted"] == true || row["expired"] == true || row.get("league").is_none() {
                out.excluded += 1;
                continue;
            }
            let member = Member::parse(account, row)?;
            if !unique.insert((member.league.clone(), member.name.to_lowercase())) {
                return Err(Failure::Identity);
            }
            out.members.push(member)
        }
        out.members
            .sort_by_key(|m| (m.league.clone(), m.name.to_lowercase()));
        Ok(out)
    }
}
#[derive(Clone)]
pub struct Character {
    pub member: Member,
    pub(crate) inner: Value,
    pub(crate) equipment: BTreeMap<String, String>,
    pub(crate) socketed: BTreeMap<String, String>,
    pub(crate) runes: BTreeMap<String, Vec<String>>,
    pub(crate) jewels: BTreeMap<u32, String>,
    pub(crate) augments: BTreeMap<u32, String>,
    pub(crate) nodes: BTreeSet<u32>,
    pub(crate) sets: BTreeMap<u32, BTreeSet<u32>>,
}
pub fn slot(item: &Value) -> Result<String> {
    Ok(match field(item, "inventoryId")? {
        "Weapon" => "Weapon 1",
        "Offhand" => "Weapon 2",
        "Weapon2" => "Weapon 1 Swap",
        "Offhand2" => "Weapon 2 Swap",
        "Weapon3" => "Weapon 1 Set 3",
        "Offhand3" => "Weapon 2 Set 3",
        "Helm" => "Helmet",
        "BodyArmour" => "Body Armour",
        "Gloves" => "Gloves",
        "Boots" => "Boots",
        "Amulet" => "Amulet",
        "Ring" => "Ring 1",
        "Ring2" => "Ring 2",
        "Ring3" => "Ring 3",
        "Belt" => "Belt",
        "IncursionArmLeft" => "Arm 2",
        "IncursionArmRight" => "Arm 1",
        "IncursionLegLeft" => "Leg 2",
        "IncursionLegRight" => "Leg 1",
        "AssassinCoin1" => "Prospero's Coin 1",
        "AssassinCoin2" => "Prospero's Coin 2",
        "Flask" => {
            let x = number(item, "x")?;
            return match x {
                0 | 1 => Ok(format!("Flask {}", x + 1)),
                2..=7 => Ok(format!("Charm {}", x - 1)),
                _ => Err(invalid("x")),
            };
        }
        _ => return Err(invalid("inventoryId")),
    }
    .to_owned())
}
fn object_list<'a>(v: &'a Value, key: &'static str, limit: usize) -> Result<&'a [Value]> {
    v.get(key)
        .and_then(Value::as_array)
        .filter(|a| a.len() <= limit && a.iter().all(Value::is_object))
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(key))
}
fn checked_nodes(v: &Value) -> Result<BTreeSet<u32>> {
    let list = v
        .as_array()
        .filter(|a| a.len() <= 2048)
        .ok_or(Failure::Invalid)?;
    let mut ids = BTreeSet::new();
    for x in list {
        let id = x
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or(Failure::Invalid)?;
        if !ids.insert(id) {
            return Err(Failure::Invalid);
        }
    }
    Ok(ids)
}
fn scrub(v: &mut Value, depth: u8) -> Result<()> {
    if depth > 24 {
        return Err(Failure::Invalid);
    }
    match v {
        Value::Array(a) => {
            for item in a {
                scrub(item, depth + 1)?;
            }
        }
        Value::Object(o) => {
            o.retain(|name, _| {
                !matches!(
                    name.as_str(),
                    "note"
                        | "forum_note"
                        | "icon"
                        | "account"
                        | "accountName"
                        | "league"
                        | "socketedIn"
                        | "inventory"
                        | "username"
                )
            });
            for (key, value) in o {
                if matches!(
                    key.to_lowercase().as_str(),
                    "access_token"
                        | "refresh_token"
                        | "authorization"
                        | "token"
                        | "code_verifier"
                        | "cookie"
                        | "client_secret"
                ) {
                    return Err(Failure::Invalid);
                }
                scrub(value, depth + 1)?;
            }
        }
        Value::String(s) if s.len() > 32768 || s.contains('\0') => return Err(Failure::Invalid),
        _ => {}
    }
    Ok(())
}
fn check_gem(item: &Value, require_level: bool) -> Result<()> {
    let mut has_level = false;
    field(item, "typeLine")?;
    if item.get("support").is_some_and(|v| !v.is_boolean()) {
        return Err(invalid("support"));
    }
    if item.get("properties").is_some() {
        for value in object_list(item, "properties", 48)? {
            let key = value
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("properties.name"))?;
            if matches!(key, "Level" | "Quality") {
                if key == "Level" && std::mem::replace(&mut has_level, true) {
                    return Err(invalid("properties.Level"));
                }
                let amount = value["values"][0][0]
                    .as_str()
                    .and_then(|v| {
                        v.split(|c: char| !c.is_ascii_digit())
                            .find(|s| !s.is_empty())
                    })
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or_else(|| invalid("properties.values"))?;
                if amount > 100 || key == "Level" && amount == 0 {
                    return Err(invalid("properties.values"));
                }
            }
        }
    }
    if require_level && !has_level {
        return Err(invalid("properties.Level"));
    }
    Ok(())
}
// GGG deprecated the numeric frame. Pinned PoB2 releases still consume it.
// Accept only unambiguous replacements for the four standard item rarities.
fn normalize_frame(item: &mut Value) -> Result<()> {
    let standard = |key| -> Result<u32> {
        match field(item, key)? {
            "Normal" => Ok(0),
            "Magic" => Ok(1),
            "Rare" => Ok(2),
            "Unique" => Ok(3),
            _ => Err(invalid(key)),
        }
    };
    let frame = if item.get("frameType").is_some() {
        let n = number(item, "frameType")?;
        if n > 20 {
            return Err(invalid("frameType"));
        }
        n
    } else if item.get("frameTypeId").is_some() {
        standard("frameTypeId")?
    } else {
        standard("rarity")?
    };
    if frame <= 3 {
        for key in ["frameTypeId", "rarity"] {
            if item.get(key).is_some() && standard(key)? != frame {
                return Err(invalid(key));
            }
        }
    }
    item["frameType"] = json!(frame);
    Ok(())
}
fn gear_id(item: &mut Value) -> Result<String> {
    normalize_frame(item)?;
    let id = field(item, "id")?;
    if !valid_id(id) {
        return Err(invalid("id"));
    }
    field(item, "baseType")?;
    field(item, "typeLine")?;
    if !item["identified"].is_boolean() {
        return Err(invalid("identified"));
    }
    if !item["name"].is_string() {
        return Err(invalid("name"));
    }
    if number(item, "ilvl")? > 100 {
        return Err(invalid("ilvl"));
    }
    for key in [
        "sockets",
        "socketedItems",
        "properties",
        "requirements",
        "grantedSkills",
    ] {
        if item.get(key).is_some() {
            object_list(item, key, 64)?;
        }
    }
    for key in ["implicitMods", "explicitMods", "enchantMods", "runeMods"] {
        if let Some(v) = item.get(key)
            && !v.as_array().is_some_and(|l| {
                l.len() <= 128
                    && l.iter()
                        .all(|line| line.is_string() || line["description"].is_string())
            })
        {
            return Err(invalid(key));
        }
    }
    Ok(id.into())
}
impl Character {
    pub fn parse(account: &str, selected: &Member, envelope: Value) -> Result<Self> {
        selected.validate()?;
        let raw = envelope
            .get("character")
            .filter(|v| v.is_object())
            .ok_or_else(|| invalid("character"))?;
        let member = Member::parse(account, raw)?;
        if !member.same(selected) || member.class != selected.class || member.level < selected.level
        {
            return Err(Failure::Identity);
        }
        // The current PoB2 importer has no destination for Squire equipment.
        // Never replace a complete build with one silently missing these items.
        if let Some(items) = raw.get("squire")
            && !items
                .as_array()
                .ok_or_else(|| invalid("squire"))?
                .is_empty()
        {
            return Err(Failure::UnsupportedSquire);
        }
        let mut equipment = BTreeMap::new();
        let mut socketed = BTreeMap::new();
        let mut runes = BTreeMap::new();
        let mut augments = BTreeMap::new();
        let mut jewels = BTreeMap::new();
        let mut ids = BTreeSet::new();
        let mut gear = object_list(raw, "equipment", 128)?.to_vec();
        for (i, item) in gear.iter_mut().enumerate() {
            let at = entry("equipment", i);
            if item["inventoryId"] == "Chakra" {
                let x = number(item, "x").map_err(&at)?;
                if x > 64
                    || augments
                        .insert(x, field(item, "baseType").map_err(&at)?.to_owned())
                        .is_some()
                {
                    return Err(at(invalid("x")));
                }
                continue;
            }
            let id = gear_id(item).map_err(&at)?;
            let name = slot(item).map_err(&at)?;
            if !ids.insert(id.clone()) {
                return Err(at(invalid("id")));
            }
            if equipment.insert(name.clone(), id).is_some() {
                return Err(at(invalid("inventoryId")));
            }
            let mut used = BTreeSet::new();
            let sockets: Vec<_> = item["sockets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| s["type"] == "jewel")
                .collect();
            let mut inserts = Vec::new();
            for gem in item
                .get_mut("socketedItems")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                // ImportSocketedItems consumes runes in response order. Only
                // jewels require a position to identify the destination slot.
                let base =
                    field(gem, "baseType").map_err(|_| at(invalid("socketedItems.baseType")))?;
                let position = gem
                    .get("socket")
                    .map(|_| number(gem, "socket"))
                    .transpose()
                    .map_err(|_| at(invalid("socketedItems.socket")))?
                    .map(|n| n as usize);
                if position.is_some_and(|p| p >= sockets.len() || !used.insert(p)) {
                    return Err(at(invalid("socketedItems.socket")));
                }
                if let Some(pos) = position.filter(|&p| sockets[p]) {
                    let socket = sockets[..=pos].iter().filter(|v| **v).count();
                    let id = gear_id(gem).map_err(|_| at(invalid("socketedItems.jewel")))?;
                    if !ids.insert(id.clone()) {
                        return Err(at(invalid("socketedItems.id")));
                    }
                    socketed.insert(format!("{name} Jewel Socket {socket}"), id);
                } else {
                    if matches!(base, "Diamond" | "Emerald" | "Ruby" | "Sapphire") {
                        return Err(at(invalid("socketedItems.jewel.socket")));
                    }
                    inserts.push(base.to_owned());
                }
            }
            let declared = sockets.iter().filter(|v| !**v).count();
            if inserts.len() > declared {
                // Some responses list fewer sockets than actual inserts, even [].
                // Explicit positions were checked above. A missing rune slot
                // can only be appended if every jewel position is accounted for.
                if sockets
                    .iter()
                    .enumerate()
                    .any(|(i, jewel)| *jewel && !used.contains(&i))
                {
                    return Err(at(invalid("sockets.capacity")));
                }
                let slots = item
                    .as_object_mut()
                    .unwrap()
                    .entry("sockets")
                    .or_insert(json!([]))
                    .as_array_mut()
                    .ok_or_else(|| at(invalid("sockets")))?;
                slots.resize(
                    slots.len() + inserts.len() - declared,
                    json!({"type":"rune"}),
                );
            }
            if !inserts.is_empty() {
                runes.insert(name, inserts);
            }
        }
        let mut tree_jewels = object_list(raw, "jewels", 256)?.to_vec();
        for (i, item) in tree_jewels.iter_mut().enumerate() {
            let at = entry("jewels", i);
            let id = gear_id(item).map_err(&at)?;
            if item["inventoryId"] != "PassiveJewels" {
                return Err(at(invalid("inventoryId")));
            }
            if !ids.insert(id.clone()) {
                return Err(at(invalid("id")));
            }
            if jewels.insert(number(item, "x").map_err(&at)?, id).is_some() {
                return Err(at(invalid("x")));
            }
        }
        for (i, skill) in object_list(raw, "skills", 128)?.iter().enumerate() {
            let at = entry("skills", i);
            // A top-level skill can be a default attack without requirements
            // or an item grant. The signed bridge checks a missing level against
            // the actual weapon pairs and grants, before returning any XML.
            if skill.get("weaponRequirements").is_some() {
                object_list(skill, "weaponRequirements", 16).map_err(&at)?;
            }
            check_gem(skill, false).map_err(&at)?;
            if skill.get("socketedItems").is_some() {
                for support in object_list(skill, "socketedItems", 32).map_err(&at)? {
                    check_gem(support, support["support"] != true)
                        .map_err(|_| at(invalid("socketedItems.gem")))?;
                }
            }
        }
        let mut passives = raw
            .get("passives")
            .filter(|p| p.is_object())
            .cloned()
            .ok_or_else(|| invalid("passives"))?;
        let nodes = checked_nodes(&passives["hashes"]).map_err(|_| invalid("passives.hashes"))?;
        for key in ["specialisations", "skill_overrides", "jewel_data"] {
            if passives[key].as_array().is_some_and(Vec::is_empty) {
                passives[key] = json!({})
            }
        }
        if let Some(quests) = passives.get("quest_stats")
            && !quests
                .as_array()
                .is_some_and(|l| l.len() <= 512 && l.iter().all(Value::is_string))
        {
            return Err(invalid("passives.quest_stats"));
        }
        for key in ["skill_overrides", "jewel_data"] {
            for (k, v) in passives[key].as_object().ok_or_else(|| invalid(key))? {
                if k.parse::<u32>().is_err() || !v.is_object() {
                    return Err(invalid(key));
                }
            }
        }
        let mut sets = BTreeMap::new();
        for (key, values) in passives["specialisations"]
            .as_object()
            .ok_or_else(|| invalid("passives.specialisations"))?
        {
            let number = match key.as_str() {
                "set1" => 1,
                "set2" => 2,
                "set3" => 3,
                _ => return Err(invalid("passives.specialisations")),
            };
            let list = checked_nodes(values).map_err(|_| invalid("passives.specialisations"))?;
            if sets.values().any(|v: &BTreeSet<u32>| !v.is_disjoint(&list)) {
                return Err(invalid("passives.specialisations"));
            }
            sets.insert(number, list);
        }
        let mut inner = json!({"name":member.name,"class":member.class,"level":member.level,"equipment":gear,"jewels":tree_jewels,"skills":raw["skills"],"passives":passives});
        scrub(&mut inner, 0).map_err(|_| invalid("character content"))?;
        inner["league"] = json!(member.league);
        Ok(Self {
            member,
            inner,
            equipment,
            socketed,
            runes,
            jewels,
            augments,
            nodes,
            sets,
        })
    }
    pub fn digest(&self) -> String {
        hash(&self.inner.to_string())
    }
    pub fn counts(&self) -> [usize; 5] {
        [
            self.equipment.len(),
            self.jewels.len(),
            self.augments.len(),
            self.nodes.len(),
            self.sets.values().map(BTreeSet::len).sum(),
        ]
    }
}
