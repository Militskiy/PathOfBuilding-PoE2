//! Independently verify the structure saved by PoB2, including the reloaded copy.
use crate::{
    account::Character,
    build::{self, Layout, active, active_id, attr, children},
    engine::Stats,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use xmltree::Element;

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || a.strip_prefix("Spectre:").is_some() && b.contains("Spectre")
        || a.strip_prefix("Companion:").is_some()
            && (b.contains("Companion") || b.contains("Beast"))
}
fn clean(name: &str) -> String {
    name.split('[')
        .map(|piece| match piece.split_once(']') {
            None => piece.to_owned(),
            Some((inner, remaining)) => {
                format!("{}{remaining}", inner.rsplit('|').next().unwrap_or(inner))
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
fn property(gem: &Value, key: &str) -> Option<u32> {
    let props = gem.get("properties")?.as_array()?;
    let index = props
        .iter()
        .position(|v| v["name"].as_str().is_some_and(|name| clean(name) == key))?;
    let value = |i: usize| props.get(i)?.get("values")?.get(0)?.get(0)?.as_str();
    let mut line = value(index)?;
    if key == "Level"
        && let Some(next) = value(index + 1).filter(|s| s.contains(" from Gem"))
    {
        line = next
    }
    line.split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())?
        .parse()
        .ok()
}
fn same_gem(raw: &Value, e: &Element) -> bool {
    let Some(name) = attr(e, "nameSpec") else {
        return false;
    };
    let Some(expected) = raw["typeLine"].as_str() else {
        return false;
    };
    same_name(&clean(expected), name)
        && [("Level", "level"), ("Quality", "quality")]
            .iter()
            .all(|(label, key)| {
                property(raw, label).is_none_or(|value| {
                    attr(e, key).and_then(|v| v.parse::<u32>().ok()) == Some(value)
                })
            })
}
fn check_skills(root: &Element, character: &Character) -> Result<()> {
    let set = active(
        root.get_child("Skills").unwrap(),
        "SkillSet",
        "activeSkillSet",
    )?;
    let mut groups = children(set, "Skill").collect::<Vec<_>>();
    for skill in character.inner["skills"]
        .as_array()
        .context("Missing skill groups")?
    {
        let expected = std::iter::once(skill)
            .chain(skill["socketedItems"].as_array().into_iter().flatten())
            .collect::<Vec<_>>();
        let i = groups
            .iter()
            .position(|group| {
                let gems = children(group, "Gem").collect::<Vec<_>>();
                gems.len() == expected.len()
                    && gems
                        .iter()
                        .zip(&expected)
                        .all(|(saved, raw)| same_gem(raw, saved))
            })
            .context("PoB2 skipped or altered a skill group, support or gem level")?;
        groups.remove(i);
    }
    ensure!(
        groups.iter().all(|g| attr(g, "source").is_some()),
        "An old skill group remained after import"
    );
    Ok(())
}
fn uid(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|s| s.trim().strip_prefix("Unique ID: "))
}
pub fn nodes(e: &Element) -> Result<BTreeSet<u32>> {
    attr(e, "nodes")
        .unwrap_or("")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| Ok(s.parse()?))
        .collect()
}
fn check_tree(doc: &Element, ch: &Character) -> Result<()> {
    let spec = build::active_tree(doc)?;
    let saved = nodes(spec)?;
    ensure!(
        attr(spec, "treeVersion").is_some() && ch.nodes.is_subset(&saved),
        "PoB2 skipped passive allocations"
    );
    for i in 1..=3 {
        let expected = ch.sets.get(&i).cloned().unwrap_or_default();
        let actual = spec
            .get_child(format!("WeaponSet{i}").as_str())
            .map(nodes)
            .transpose()?
            .unwrap_or_default();
        ensure!(
            actual == expected && expected.is_subset(&saved),
            "Weapon set passives failed verification"
        );
    }
    let item_map = build::item_map(doc)?;
    let mut jewels = BTreeSet::new();
    if let Some(sockets) = spec.get_child("Sockets") {
        for jewel in children(sockets, "Socket") {
            let Some(id) = attr(jewel, "itemId").filter(|s| *s != "0") else {
                continue;
            };
            let text = item_map.get(id).context("A jewel was skipped")?;
            let node = attr(jewel, "nodeId")
                .context("Missing jewel socket")?
                .parse::<u32>()?;
            ensure!(
                saved.contains(&node) && jewels.insert(uid(text).context("Jewel has no identity")?),
                "Invalid jewel socket"
            );
        }
    }
    ensure!(
        jewels == ch.jewels.values().map(String::as_str).collect(),
        "Jewel identities changed during import"
    );
    if let Some(entries) = ch.inner["passives"]["skill_overrides"].as_object() {
        for (id, info) in entries {
            let id = id.parse::<u32>()?;
            ensure!(saved.contains(&id), "Override for an unallocated passive");
            let overrides = spec
                .get_child("Overrides")
                .context("Missing passive override")?;
            let attr_name = match info["name"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .as_str()
            {
                "strength" | "str" => Some("strNodes"),
                "dexterity" | "dex" => Some("dexNodes"),
                "intelligence" | "int" => Some("intNodes"),
                _ => None,
            };
            let found = overrides
                .children
                .iter()
                .filter_map(|n| n.as_element())
                .any(|n| {
                    if let Some(key) = attr_name {
                        attr(n, key).is_some_and(|list| {
                            list.split(',').any(|v| v.parse::<u32>().ok() == Some(id))
                        })
                    } else {
                        ["nodeId", "node", "id"]
                            .iter()
                            .any(|key| attr(n, key).and_then(|v| v.parse::<u32>().ok()) == Some(id))
                    }
                });
            ensure!(found, "Unsupported passive choice. Previous build kept.");
        }
    }
    Ok(())
}
pub(super) fn boss_reward(doc: &Element) -> Result<Option<&Element>> {
    let config = active(
        doc.get_child("Config")
            .context("Missing quest configuration")?,
        "ConfigSet",
        "activeConfigSet",
    )?;
    Ok(children(config, "Placeholder").find(|n| attr(n, "name") == Some("configBossFaceBroken")))
}
fn check_quests(doc: &Element, ch: &Character, warnings: &mut Vec<String>) -> Result<()> {
    let Some(quests) = ch.inner["passives"].get("quest_stats") else {
        warnings.push(
            "GGG omitted optional quest stats. Check quest rewards and resistance penalties."
                .to_owned(),
        );
        return Ok(());
    };
    for quest in quests.as_array().context("Malformed quest data")? {
        let text = clean(quest.as_str().context("Malformed quest")?).to_lowercase();
        if let Some(count) = text.strip_suffix(" broken boss faces") {
            ensure!(
                boss_reward(doc)?.and_then(|n| attr(n, "number")) == Some(count),
                "Quest progress was not saved"
            );
        } else {
            warnings.push("This version of PoB2 does not map every quest modifier. Check quest rewards and resistance penalties.".to_owned())
        }
    }
    Ok(())
}
pub fn imported(
    ch: &Character,
    xml: &str,
    stats: &Stats,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let doc = build::parse(xml)?;
    let layout = Layout::read(&doc)?;
    ensure!(
        layout.level == ch.member.level
            && stats.level == layout.level
            && (layout.class == ch.member.class
                || layout.ascendancy == ch.member.class
                || attr(build::active_tree(&doc)?, "ascendancyInternalId")
                    == Some(ch.member.class.as_str()))
            && stats.class.as_ref() == Some(&layout.class),
        "The calculated class or level changed"
    );
    ensure!(
        layout.gear.len() == ch.equipment.len() + ch.socketed.len(),
        "An old equipped item remained or a new item was skipped"
    );
    for (name, id) in ch.equipment.iter().chain(&ch.socketed) {
        ensure!(
            layout.gear.get(name).and_then(|text| uid(text)) == Some(id)
                && stats.slots.contains_key(name),
            "An equipped item was skipped or is in the wrong slot"
        );
    }
    let set = active(doc.get_child("Items").unwrap(), "ItemSet", "activeItemSet")?;
    let actual = children(set, "RuneSlot")
        .enumerate()
        .filter_map(|(i, e)| {
            attr(e, "runeName")
                .filter(|s| *s != "None")
                .map(|name| (i as u32, name.to_owned()))
        })
        .collect::<BTreeMap<_, _>>();
    ensure!(actual == ch.augments, "One or more rune slots changed");
    check_tree(&doc, ch)?;
    check_skills(&doc, ch)?;
    check_quests(&doc, ch, warnings)?;
    ensure!(
        stats.weapon_set == layout.weapon_set
            && stats.stat("life").is_some_and(|v| v > 0.)
            && stats.values.values().all(|v| v.is_finite()),
        "Invalid calculated output or weapon set"
    );
    if let Some(skill) = layout.main_skill() {
        ensure!(
            stats.skill == skill.name
                || !skill.skill_id.is_empty() && stats.skill_id == skill.skill_id,
            "PoB2 changed the selected skill"
        );
    } else {
        warnings.push("Select a valid active skill before comparing damage.".into());
    }
    if stats.skill_disabled.is_some() {
        warnings.push("The selected skill is disabled. Damage comparisons are unavailable.".into())
    }
    if let Some(message) = &stats.mechanic_warning {
        warnings.push(message.clone())
    }
    Ok(())
}
pub fn restore(previous: &str, xml: &str, warnings: &mut Vec<String>) -> Result<String> {
    if previous.is_empty() {
        return Ok(xml.to_owned());
    }
    let old = Layout::from_xml(previous)?;
    let after = Layout::from_xml(xml)?;
    ensure!(
        old.weapon_set == after.weapon_set && old.class == after.class,
        "Active weapon set or base class changed"
    );
    if let Some(skill) = old.main_skill() {
        if let Some(selected) = skill.resolve(&after.skills) {
            if after.main == selected.group {
                return Ok(xml.to_owned());
            }
            return build::variant(xml, &BTreeMap::new(), Some(&selected.key()), None);
        }
        warnings.push("The previous skill is missing or ambiguous. Review the current skill before comparing damage.".into());
    }
    Ok(xml.to_owned())
}
fn gem_plan(group: &Element) -> Vec<Vec<(String, String)>> {
    children(group, "Skill")
        .filter(|skill| attr(skill, "source").is_none())
        .map(|skill| {
            children(skill, "Gem")
                .map(|gem| {
                    (
                        attr(gem, "nameSpec").unwrap_or_default().to_owned(),
                        attr(gem, "level").unwrap_or("1").to_owned(),
                    )
                })
                .collect()
        })
        .collect()
}
fn item_preserved(before: &str, after: &str) -> bool {
    let lines = |s: &str| {
        s.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let old = lines(before);
    let mut new = lines(after);
    // Saving a minimal plan materializes the base defences, level and quality.
    // Never ignore an existing explicit value or a removed modifier.
    for prefix in [
        "Armour: ",
        "Energy Shield: ",
        "Evasion Rating: ",
        "LevelReq: ",
        "Quality: ",
        "Item Level: ",
    ] {
        if !old.iter().any(|s| s.starts_with(prefix)) {
            new.retain(|s| !s.starts_with(prefix))
        }
    }
    old == new
}
/// Check preserved plans by semantic identity. PoB2 can renumber items across a round trip.
pub fn preserved(before: &str, after: &str) -> Result<()> {
    let old = build::parse(before)?;
    let now = build::parse(after)?;
    for (section, kind, key) in [
        ("Items", "ItemSet", "activeItemSet"),
        ("Skills", "SkillSet", "activeSkillSet"),
        ("Config", "ConfigSet", "activeConfigSet"),
    ] {
        let Some(source) = old.get_child(section) else {
            continue;
        };
        let saved = now
            .get_child(section)
            .context("A saved section disappeared")?;
        ensure!(
            active_id(source, key) == active_id(saved, key),
            "A selected set changed"
        );
        for set in children(source, kind) {
            let id = active_id(set, "id");
            let retained = children(saved, kind)
                .find(|s| active_id(s, "id") == id)
                .context("PoB2 removed a planned set")?;
            if let Some(title) = attr(set, "title").filter(|s| !s.is_empty()) {
                ensure!(
                    attr(retained, "title") == Some(title),
                    "A saved set name changed"
                )
            }
            if id == active_id(source, key) {
                continue;
            }
            match section {
                "Items" => {
                    let a = build::selected_items(set, &build::item_map(&old)?)?;
                    let b = build::selected_items(retained, &build::item_map(&now)?)?;
                    ensure!(
                        a.len() == b.len()
                            && a.iter()
                                .all(|(n, v)| b.get(n).is_some_and(|text| item_preserved(v, text))),
                        "An inactive item plan changed. The previous build is unchanged."
                    )
                }
                "Skills" => ensure!(
                    gem_plan(set) == gem_plan(retained),
                    "An inactive skill plan changed"
                ),
                _ => {
                    for input in children(set, "Input") {
                        ensure!(
                            children(retained, "Input").any(|v| v.attributes == input.attributes),
                            "Inactive configuration changed"
                        )
                    }
                }
            }
        }
    }
    let prior = old.get_child("Tree").unwrap();
    let current = now.get_child("Tree").unwrap();
    ensure!(
        active_id(prior, "activeSpec") == active_id(current, "activeSpec"),
        "A different tree was selected"
    );
    for (i, spec) in children(prior, "Spec").enumerate() {
        if (i + 1).to_string() != active_id(prior, "activeSpec") {
            let other = children(current, "Spec")
                .nth(i)
                .context("A passive plan disappeared")?;
            ensure!(nodes(spec)? == nodes(other)?, "A passive plan changed")
        }
    }
    Ok(())
}
