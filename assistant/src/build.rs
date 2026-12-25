//! Structural validation and lookup on disposable PoB2 XML. A snapshot is never edited in place.
use anyhow::{Context, Result, ensure};
use xmltree::Element;

pub const MAX_XML: usize = 8_000_000;

pub fn parse(xml: &str) -> Result<Element> {
    ensure!(
        xml.len() <= MAX_XML && !xml.contains("<!") && !xml.contains('\0'),
        "Only bounded PoB2 XML without declarations is supported"
    );
    // Reject pathological nesting before constructing a recursive XML tree.
    let mut depth = 0_i32;
    for tag in xml.split('<').skip(1) {
        let (tag, _) = tag.split_once('>').context("Unclosed XML tag")?;
        if tag.starts_with('/') {
            depth -= 1;
        } else if !tag.starts_with('?') && !tag.trim_end().ends_with('/') {
            depth += 1;
        }
        ensure!((0..=96).contains(&depth), "Invalid build depth");
    }
    ensure!(depth == 0, "Incomplete build");
    let root = Element::parse(xml.as_bytes()).map_err(|_| anyhow::anyhow!("Malformed PoB2 XML"))?;
    ensure!(root.name == "PathOfBuilding2", "Unexpected build type");
    for name in ["Build", "Items", "Skills", "Tree"] {
        ensure!(
            children(&root, name).count() == 1,
            "Expected one {name} section"
        );
    }
    let build = root.get_child("Build").unwrap();
    ensure!(
        attr(build, "targetVersion").is_some()
            && attr(build, "level")
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|v| (1..=100).contains(&v)),
        "Missing target or level"
    );
    Ok(root)
}
pub fn attr<'a>(element: &'a Element, key: &str) -> Option<&'a str> {
    element.attributes.get(key).map(|s| s.as_str())
}
pub fn children<'a>(element: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> {
    element
        .children
        .iter()
        .filter_map(|child| child.as_element())
        .filter(move |child| child.name == name)
}
pub fn slot_raw<'a>(
    root: &'a Element,
    set_id: &str,
    slot_name: &str,
) -> Option<std::borrow::Cow<'a, str>> {
    let items = root.get_child("Items")?;
    let set = children(items, "ItemSet").find(|s| attr(s, "id") == Some(set_id))?;
    let slot = children(set, "Slot").find(|s| attr(s, "name") == Some(slot_name))?;
    let id = attr(slot, "itemId")?;
    children(items, "Item")
        .find(|s| attr(s, "id") == Some(id))?
        .get_text()
}

#[cfg(test)]
mod parse_tests {
    use super::*;
    use crate::engine::DEMO;
    #[test]
    fn rejects_truncated_and_ambiguous_documents() {
        for value in [
            DEMO.replace("</Tree>", "</Unknown>"),
            DEMO.replace("<Build ", "<Build/><Build "),
            DEMO.replace("<Tree ", "<!DOCTYPE Tree><Tree "),
            DEMO.replace("</Tree>", ""),
            format!("{DEMO}{DEMO}"),
        ] {
            assert!(parse(&value).is_err());
        }
        let doc = parse(DEMO).unwrap();
        assert!(
            slot_raw(&doc, "1", "Gloves")
                .unwrap()
                .contains("Trial Grasp")
        );
        assert!(slot_raw(&doc, "2", "Boots").is_none());
    }
}

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use xmltree::XMLNode;
pub type Changes = BTreeMap<String, Option<String>>;

pub fn encode(root: &Element) -> Result<String> {
    let mut bytes = Vec::new();
    root.write(&mut bytes)?;
    ensure!(bytes.len() <= MAX_XML, "The edited build is too large");
    Ok(String::from_utf8(bytes)?)
}
pub fn set(e: &mut Element, key: &str, v: impl ToString) {
    e.attributes.insert(key.into(), v.to_string());
}
pub fn active_id<'a>(container: &'a Element, key: &str) -> &'a str {
    attr(container, key).unwrap_or("1")
}
pub fn active<'a>(container: &'a Element, kind: &str, key: &str) -> Result<&'a Element> {
    let id = active_id(container, key);
    let mut selected = container
        .children
        .iter()
        .filter_map(XMLNode::as_element)
        .filter(|node| node.name == kind && active_id(node, "id") == id);
    let result = selected.next().context("Missing selected build set")?;
    ensure!(selected.next().is_none(), "Duplicate build set");
    Ok(result)
}
pub fn active_mut<'a>(
    container: &'a mut Element,
    kind: &str,
    key: &str,
) -> Result<&'a mut Element> {
    let id = active_id(container, key).to_owned();
    container
        .children
        .iter_mut()
        .filter_map(XMLNode::as_mut_element)
        .find(|node| node.name == kind && active_id(node, "id") == id)
        .context("Missing selected build set")
}
pub fn active_tree(root: &Element) -> Result<&Element> {
    let tree = root.get_child("Tree").context("Missing tree")?;
    let index = active_id(tree, "activeSpec")
        .parse::<usize>()?
        .checked_sub(1)
        .context("Invalid passive tree index")?;
    children(tree, "Spec")
        .nth(index)
        .context("Missing selected tree")
}
pub fn item_map(root: &Element) -> Result<BTreeMap<String, String>> {
    let items = root.get_child("Items").context("No item data")?;
    let mut all = BTreeMap::new();
    for item in children(items, "Item") {
        let id = attr(item, "id").context("Missing item ID")?;
        ensure!(
            (1..=1_000_000).contains(&id.parse::<u32>()?) && all.len() < 10000,
            "Invalid item index"
        );
        let text = item
            .get_text()
            .context("Missing item text")?
            .trim()
            .to_owned();
        ensure!(
            !text.is_empty() && all.insert(id.into(), text).is_none(),
            "Ambiguous item"
        );
    }
    Ok(all)
}
pub fn selected_items(
    list: &Element,
    items: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut gear = BTreeMap::new();
    let mut slots = BTreeSet::new();
    for entry in children(list, "Slot") {
        let name = attr(entry, "name").context("Missing slot name")?;
        ensure!(slots.insert(name), "Ambiguous equipped slot");
        if let Some(id) = attr(entry, "itemId").filter(|id| *id != "0") {
            gear.insert(
                name.to_owned(),
                items.get(id).context("Equipped item is missing")?.clone(),
            );
        }
    }
    Ok(gear)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Skill {
    pub group: usize,
    pub name: String,
    pub skill_id: String,
    pub level: u32,
    pub supports: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Layout {
    pub jewel_slots: BTreeSet<String>,
    pub jewels: BTreeMap<String, String>,
    pub level: u32,
    pub class: String,
    pub ascendancy: String,
    pub weapon_set: u32,
    pub item_set: String,
    pub skill_set: String,
    pub main: usize,
    pub skills: Vec<Skill>,
    pub gear: BTreeMap<String, String>,
}
impl Layout {
    pub fn from_xml(xml: &str) -> Result<Self> {
        Self::read(&parse(xml)?)
    }
    pub fn read(root: &Element) -> Result<Self> {
        let build = root.get_child("Build").context("Build missing")?;
        let items = root.get_child("Items").context("Items missing")?;
        let item_set = active_id(items, "activeItemSet").to_owned();
        let equipped = active(items, "ItemSet", "activeItemSet")?;
        let weapon_set = attr(equipped, "weaponSet")
            .or_else(|| attr(items, "weaponSet"))
            .unwrap_or("1")
            .parse()?;
        ensure!((1..=3).contains(&weapon_set), "Unsupported weapon set");
        let all = item_map(root)?;
        let gear = selected_items(equipped, &all)?;
        let mut jewel_slots: BTreeSet<String> = children(equipped, "SocketIdURL")
            .filter_map(|s| {
                attr(s, "nodeId")?
                    .parse::<u32>()
                    .ok()
                    .map(|n| format!("Jewel {n}"))
            })
            .collect();
        let mut jewels = BTreeMap::new();
        if let Some(sockets) = active_tree(root)?.get_child("Sockets") {
            for jewel in children(sockets, "Socket") {
                let node = attr(jewel, "nodeId")
                    .context("Missing jewel slot")?
                    .parse::<u32>()?;
                let name = format!("Jewel {node}");
                jewel_slots.insert(name.clone());
                if let Some(id) = attr(jewel, "itemId").filter(|s| *s != "0") {
                    ensure!(
                        jewels
                            .insert(name, all.get(id).context("Jewel item is missing")?.clone())
                            .is_none(),
                        "Duplicate jewel socket"
                    )
                }
            }
        }
        let groups = root.get_child("Skills").context("Skills missing")?;
        let skill_set = active_id(groups, "activeSkillSet").to_owned();
        let primary = active(groups, "SkillSet", "activeSkillSet")?;
        let key = format!("set{weapon_set}");
        let mut skills = Vec::new();
        for (index, group) in children(primary, "Skill").enumerate() {
            if attr(group, "enabled") == Some("false") || attr(group, &key) == Some("false") {
                continue;
            }
            let mut gems = children(group, "Gem");
            let Some(gem) = gems.next().filter(|g| attr(g, "enabled") != Some("false")) else {
                continue;
            };
            let Some(name) = attr(gem, "nameSpec").filter(|s| !s.is_empty()) else {
                continue;
            };
            skills.push(Skill {
                group: index + 1,
                name: name.to_owned(),
                skill_id: attr(gem, "skillId").unwrap_or("").into(),
                level: attr(gem, "level").unwrap_or("1").parse()?,
                supports: gems
                    .filter(|g| attr(g, "enabled") != Some("false"))
                    .filter_map(|g| attr(g, "nameSpec").map(str::to_owned))
                    .collect(),
            });
        }
        Ok(Self {
            level: attr(build, "level").context("Build level")?.parse()?,
            class: attr(build, "className").unwrap_or("Unknown").into(),
            ascendancy: attr(build, "ascendClassName").unwrap_or("None").into(),
            weapon_set,
            item_set,
            skill_set,
            main: active_id(build, "mainSocketGroup").parse()?,
            skills,
            gear,
            jewel_slots,
            jewels,
        })
    }
    pub fn main_skill(&self) -> Option<&Skill> {
        self.skills.iter().find(|s| s.group == self.main)
    }
    pub fn find(&self, name: &str) -> Result<&Skill> {
        let mut found = self
            .skills
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(name) || format!("#{}", s.group) == name);
        let skill = found
            .next()
            .context("Select an enabled skill in this weapon set")?;
        ensure!(
            found.next().is_none(),
            "Choose the exact group number for this skill"
        );
        Ok(skill)
    }
}
/// Apply edits to a private document. A shared item is never overwritten in another set.
pub fn variant(
    xml: &str,
    changes: &Changes,
    skill: Option<&str>,
    level: Option<u32>,
) -> Result<String> {
    let mut root = parse(xml)?;
    let layout = Layout::read(&root)?;
    let b = root.get_mut_child("Build").unwrap();
    let level = level.unwrap_or(layout.level);
    ensure!((1..=100).contains(&level), "Invalid comparison level");
    set(b, "level", level);
    set(b, "characterLevelAutoMode", false);
    if let Some(name) = skill {
        set(b, "mainSocketGroup", layout.find(name)?.group)
    }
    let items = root.get_mut_child("Items").unwrap();
    set(items, "weaponSet", layout.weapon_set);
    let mut id = children(items, "Item")
        .filter_map(|e| attr(e, "id")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let mut jewels = vec![];
    for (name, raw) in changes {
        let item_id = if let Some(raw) = raw {
            ensure!(
                !raw.trim().is_empty() && raw.len() <= 131072 && !raw.contains('\0'),
                "Invalid replacement text"
            );
            id += 1;
            let mut item = Element::new("Item");
            set(&mut item, "id", id);
            item.children
                .push(XMLNode::Text(format!("\n{}\n", raw.trim())));
            items.children.insert(0, XMLNode::Element(item));
            id
        } else {
            0
        };
        if let Some(node) = name.strip_prefix("Jewel ") {
            ensure!(
                layout.jewel_slots.contains(name),
                "Invalid or unallocated jewel socket"
            );
            jewels.push((node.to_owned(), item_id));
            continue;
        }
        let active = active_mut(items, "ItemSet", "activeItemSet")?;
        let slot = active
            .children
            .iter_mut()
            .filter_map(XMLNode::as_mut_element)
            .find(|n| n.name == "Slot" && attr(n, "name") == Some(name));
        if let Some(slot) = slot {
            set(slot, "itemId", item_id);
            slot.attributes.remove("itemPbURL");
        } else {
            let mut slot = Element::new("Slot");
            set(&mut slot, "itemId", item_id);
            set(&mut slot, "name", name);
            active.children.push(XMLNode::Element(slot))
        }
    }
    if !jewels.is_empty() {
        let tree = root.get_mut_child("Tree").context("Missing passive tree")?;
        let i = active_id(tree, "activeSpec")
            .parse::<usize>()?
            .checked_sub(1)
            .context("Missing spec")?;
        let spec = tree
            .children
            .iter_mut()
            .filter_map(XMLNode::as_mut_element)
            .filter(|n| n.name == "Spec")
            .nth(i)
            .context("Active spec missing")?;
        if spec.get_child("Sockets").is_none() {
            spec.children
                .push(XMLNode::Element(Element::new("Sockets")))
        }
        let sockets = spec.get_mut_child("Sockets").unwrap();
        for (node, id) in jewels {
            sockets.children.retain(|n| {
                !n.as_element()
                    .is_some_and(|s| s.name == "Socket" && attr(s, "nodeId") == Some(&node))
            });
            if id > 0 {
                let mut socket = Element::new("Socket");
                set(&mut socket, "nodeId", node);
                set(&mut socket, "itemId", id);
                sockets.children.push(XMLNode::Element(socket));
            }
        }
    }
    encode(&root)
}
impl Skill {
    pub fn key(&self) -> String {
        format!("#{}", self.group)
    }
    pub fn resolve<'a>(&self, options: &'a [Skill]) -> Option<&'a Skill> {
        let candidates: Vec<_> = options
            .iter()
            .filter(|s| {
                s.name == self.name && (self.skill_id.is_empty() || s.skill_id == self.skill_id)
            })
            .collect();
        if let [s] = candidates.as_slice() {
            return Some(s);
        }
        let matches: Vec<_> = candidates
            .into_iter()
            .filter(|s| s.supports == self.supports)
            .collect();
        if let [s] = matches.as_slice() {
            return Some(s);
        }
        let level_match: Vec<_> = matches
            .into_iter()
            .filter(|s| s.level == self.level)
            .collect();
        if let [s] = level_match.as_slice() {
            return Some(s);
        }
        None
    }
}
impl Layout {
    pub fn slot(&self, name: &str) -> Option<&String> {
        self.gear.get(name).or_else(|| self.jewels.get(name))
    }
}
