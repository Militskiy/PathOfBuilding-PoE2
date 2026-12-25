//! Edit only a disposable copy of the active set. Each candidate is
//! calculated against a same-level control, never against a different level.
use super::choices::{Change, Point, Step};
use crate::{
    build::{self, Layout, attr, set},
    item::without_sockets,
};
use anyhow::{Context, Result, ensure};
use xmltree::{Element, XMLNode};

fn child<'a>(root: &'a mut Element, name: &str) -> &'a mut Element {
    if root.get_child(name).is_none() {
        root.children.push(XMLNode::Element(Element::new(name)))
    }
    root.get_mut_child(name).unwrap()
}
fn add_path(root: &mut Element, path: &[Point]) -> Result<()> {
    let tree = root.get_mut_child("Tree").context("Missing tree")?;
    let index = build::active_id(tree, "activeSpec")
        .parse::<usize>()?
        .checked_sub(1)
        .context("Invalid passive selection")?;
    let spec = tree
        .children
        .iter_mut()
        .filter_map(XMLNode::as_mut_element)
        .filter(|n| n.name == "Spec")
        .nth(index)
        .context("Missing active tree")?;
    let mut ids = attr(spec, "nodes")
        .context("No editable node list in this tree")?
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    for p in path {
        let id = p.id.to_string();
        ensure!(!ids.contains(&id), "Already allocated passive {id}");
        ids.push(id.clone());
        if let Some(stat) = &p.attribute {
            let override_ = child(child(spec, "Overrides"), "AttributeOverride");
            let key = format!("{}Nodes", &stat[..3]);
            for k in ["strNodes", "dexNodes", "intNodes"] {
                override_.attributes.entry(k.to_owned()).or_default();
            }
            let values = override_
                .attributes
                .get_mut(&key)
                .context("Unknown attribute")?;
            if !values.is_empty() {
                values.push(',')
            }
            values.push_str(&id);
        }
    }
    set(spec, "nodes", ids.join(","));
    Ok(())
}
pub fn level(xml: &str, n: u32) -> Result<String> {
    build::variant(xml, &Default::default(), None, Some(n))
}
fn gear(xml: &str, slot: &str, raw: &str) -> Result<String> {
    build::variant(
        xml,
        &[(slot.into(), Some(raw.to_owned()))].into(),
        None,
        None,
    )
}
fn modify(xml: &str, step: &Step, group: usize) -> Result<String> {
    let mut root = build::parse(xml)?;
    match &step.change {
        Change::Gear { slot, item, .. } => return gear(xml, slot, &item.raw),
        Change::Passive { path, .. } => add_path(&mut root, path)?,
        change => {
            let skills = root.get_mut_child("Skills").context("Missing skills")?;
            let set_ = build::active_mut(skills, "SkillSet", "activeSkillSet")?;
            let group = set_
                .children
                .iter_mut()
                .filter_map(XMLNode::as_mut_element)
                .filter(|n| n.name == "Skill")
                .nth(group.checked_sub(1).context("Invalid group")?)
                .context("Missing active group")?;
            if let Change::Gem(level) = change {
                let base = group.get_mut_child("Gem").context("Missing base gem")?;
                ensure!(
                    attr(base, "corrupted") != Some("true"),
                    "Cannot upgrade this corrupted gem"
                );
                set(base, "level", level)
            } else if let Change::Support(Some(data)) = change {
                let mut gem = Element::new("Gem");
                for (k, v) in [
                    ("enabled", "true"),
                    ("nameSpec", step.name.as_str()),
                    ("level", "1"),
                    ("quality", "0"),
                    ("gemId", &data.gem_id),
                    ("skillId", &data.skill_id),
                ] {
                    set(&mut gem, k, v)
                }
                if let Some(v) = &data.variant_id {
                    set(&mut gem, "variantId", v)
                }
                group.children.push(XMLNode::Element(gem));
            } else {
                anyhow::bail!("Unknown support")
            }
        }
    }
    build::encode(&root)
}
pub struct Copies {
    pub control: String,
    pub changed: String,
    pub before: Option<String>,
    pub after: Option<String>,
}
impl Copies {
    pub fn new(xml: &str, step: &Step, group: usize, level_: u32) -> Result<Self> {
        let control = level(xml, level_)?;
        let changed = modify(&control, step, group)?;
        let mut before = None;
        let mut after = None;
        if let Change::Gear { slot, item, .. } = &step.change {
            let layout = Layout::from_xml(&control)?;
            if let Some(old) = layout.gear.get(slot) {
                let bare = without_sockets(old);
                if old.trim() != bare.trim() {
                    before = Some(gear(&control, slot, &bare)?)
                }
            }
            let bare = without_sockets(&item.raw);
            if item.raw.trim() != bare.trim() {
                after = Some(gear(&control, slot, &bare)?)
            }
        }
        Ok(Self {
            control,
            changed,
            before,
            after,
        })
    }
}
