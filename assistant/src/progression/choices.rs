use crate::{
    build::{Layout, Skill},
    engine::progression::{Reading, Support},
    item::{self, Item, Stats},
    money::{self, Amounts},
    optimizer::{fit, inventory},
    plans::{self, Plan, budget::Budget},
    score,
    snapshots::Snapshot,
    storage,
    trade::links,
};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    pub gems: Option<Vec<Gem>>,
    pub supports: Option<Vec<Choice>>,
    pub passives: Option<Vec<Node>>,
}
#[derive(Default, Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gem {
    pub level: u32,
    #[serde(default)]
    pub owned: bool,
    pub price: Option<Amounts>,
}
#[derive(Default, Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub name: String,
    #[serde(default)]
    pub owned: bool,
    pub price: Option<Amounts>,
}
#[derive(Default, Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: u32,
    pub attribute: Option<String>,
}
const ATTRIBUTES: [&str; 3] = ["strength", "dexterity", "intelligence"];
fn payment(owned: bool, price: &Option<Amounts>) -> Result<Option<Amounts>> {
    if owned {
        ensure!(price.is_none(), "Use owned=true or supply a price");
        return Ok(Some(Amounts::new()));
    }
    let Some(price) = price else { return Ok(None) };
    ensure!(price.len() == 1, "Supply exactly one price");
    let (currency, amount) = price.first_key_value().unwrap();
    let map = [(item::currency(currency)?, *amount)].into();
    money::validate(&map, true)?;
    Ok(Some(map))
}
impl Choices {
    pub fn validate(&self) -> Result<()> {
        let mut levels = BTreeSet::new();
        for g in self.gems.iter().flatten() {
            ensure!(
                (1..=20).contains(&g.level) && levels.insert(g.level),
                "Use distinct gem levels from 1 to 20"
            );
            payment(g.owned, &g.price)?;
        }
        let mut names = BTreeSet::new();
        for g in self.supports.iter().flatten() {
            plans::token(&g.name)?;
            ensure!(
                names.len() < 100 && g.name.len() <= 120 && names.insert(g.name.to_lowercase()),
                "Use up to 100 distinct named supports including tier"
            );
            payment(g.owned, &g.price)?;
        }
        let mut nodes = BTreeSet::new();
        for n in self.passives.iter().flatten() {
            ensure!(
                nodes.len() < 100
                    && n.id > 0
                    && nodes.insert(n.id)
                    && n.attribute
                        .as_ref()
                        .is_none_or(|a| ATTRIBUTES.contains(&a.as_str())),
                "Use up to 100 distinct positive node IDs and valid attributes"
            );
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Point {
    pub id: u32,
    pub name: String,
    pub effect: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribute: Option<String>,
}
#[derive(Debug, Clone)]
pub enum Change {
    Gear {
        slot: String,
        id: String,
        item: Box<Item>,
    },
    Gem(u32),
    Support(Option<Box<Support>>),
    Passive {
        target: u32,
        root: Option<u32>,
        path: Vec<Point>,
    },
}
#[derive(Debug, Clone)]
pub struct Step {
    pub change: Change,
    pub name: String,
    pub requires: Stats,
    pub price: Option<Amounts>,
    pub details: Value,
    pub estimate: Stats,
    pub issue: Option<String>,
    pub stale: bool,
}
impl Step {
    fn new(change: Change, name: String, price: Option<Amounts>) -> Self {
        Self {
            change,
            name,
            price,
            details: json!({}),
            requires: Stats::new(),
            estimate: Stats::new(),
            issue: None,
            stale: false,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self.change {
            Change::Gear { .. } => "gear",
            Change::Gem(_) => "gem",
            Change::Support(_) => "support",
            Change::Passive { .. } => "passive",
        }
    }
    pub fn points(&self) -> u32 {
        if let Change::Passive { path, .. } = &self.change {
            path.len() as u32
        } else {
            0
        }
    }
    pub fn level(&self) -> u32 {
        self.requires.get("level").copied().unwrap_or_default() as u32
    }
    pub fn conflicts(&self, other: &Self) -> bool {
        match (&self.change, &other.change) {
            (Change::Gear { slot: a, id: i, .. }, Change::Gear { slot: b, id: j, .. }) => {
                a == b || i == j
            }
            (Change::Support(Some(a)), Change::Support(Some(b))) => {
                a.families.keys().any(|k| b.families.contains_key(k))
            }
            (Change::Gem(_), Change::Gem(_)) | (Change::Passive { .. }, Change::Passive { .. }) => {
                true
            }
            _ => false,
        }
    }
    pub fn describe(&self, budget: &Budget, level: u32) -> Value {
        let mut req = json!(self.requires);
        let mut points = json!(0);
        match &self.change {
            Change::Gem(n) => req["gem_level"] = json!(n),
            Change::Support(s) => {
                req["free_support_socket"] = json!(1);
                req["tier"] = json!(s.as_ref().map(|g| g.tier));
            }
            Change::Passive { target, root, path } => {
                req["node"] = json!(target);
                req["root"] = json!(root);
                req["path"] = json!(path);
                points = if path.is_empty() {
                    Value::Null
                } else {
                    json!(path.len())
                };
            }
            _ => (),
        }
        let mut result = json!({"name":self.name,"kind":self.kind(),"requires":req,"at_level":level,
            "cost":{"unit":budget.unit,"amount":self.price.as_ref().and_then(|p|budget.quote(p)),"prices":self.price,"points":points}});
        result
            .as_object_mut()
            .unwrap()
            .extend(self.details.as_object().unwrap().clone());
        result
    }
}
pub fn gear(
    db: &Connection,
    s: &Snapshot,
    layout: &Layout,
    plan: &Plan,
    at: i64,
) -> Result<Vec<Step>> {
    let mut extended = layout.clone();
    extended.level = u32::MAX;
    let (owned, _) = inventory::owned(db, s, &extended, &plan.slots, at)?;
    let rules = storage::rules(db)?;
    let mut seen = layout
        .gear
        .values()
        .chain(layout.jewels.values())
        .map(|r| item::fingerprint(r))
        .collect::<BTreeSet<_>>();
    seen.extend(crate::purchases::obsolete(db, s)?.into_keys());
    let mut out = vec![];
    let mut add = |id: &str,
                   slots: &[String],
                   item: Item,
                   ask: Option<&plans::Offer>|
     -> Result<()> {
        let compatible = crate::gear::positions(&item, layout);
        let duplicate = !seen.insert(item.id());
        let grade = score::grade(&item, &rules);
        for slot in slots {
            let previous = layout.gear.get(slot).map(|r| Item::parse(r)).transpose()?;
            let price = ask.map_or_else(|| Some(Amounts::new()), |a| a.price.clone());
            let mut step = Step::new(
                Change::Gear {
                    slot: slot.clone(),
                    id: id.into(),
                    item: Box::new(item.clone()),
                },
                item.name.clone(),
                price,
            );
            step.estimate = fit::delta(
                &previous
                    .as_ref()
                    .map(|r| r.stats.clone())
                    .unwrap_or_default(),
                &item.stats,
                true,
            );
            step.requires = item
                .requirements
                .fields()
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|(k, n)| (k.to_owned(), n as f64))
                .collect();
            step.details = json!({"slot":slot,"id":id,"owned":ask.is_none(),"points":grade.points,"replaces":previous.map(|i|i.name)});
            if let Some(ask) = ask {
                step.issue = ask.issue(&s.league, plan.requires_link());
                if step.issue.is_none() {
                    step.details["trade_link"] = json!(links::recheck(
                        &s.league,
                        &item,
                        ask.trade_url.as_deref(),
                        None,
                        ask.observed(),
                        at
                    )?);
                }
                step.stale = ask.stale(at);
                step.details["stale"] = json!(step.stale);
                step.details["time_unknown"] = json!(ask.observed().is_none());
                step.details["observed_at"] = json!(ask.observed_at);
                step.details["availability_confirmed"] = json!(false);
            }
            if duplicate {
                step.issue = Some("Same equipped, superseded or owned copy.".into())
            }
            if !compatible.contains(slot) || !plan.slots.contains(slot) {
                step.issue = Some("Incompatible or unidentified gear.".into())
            }
            out.push(step);
        }
        Ok(())
    };
    for e in owned {
        add(&e.id, &e.slots, e.item, None)?
    }
    for e in &plan.listings {
        add(&e.id, &e.slots, Item::parse(&e.item)?, Some(e))?
    }
    Ok(out)
}

fn default_gems(r: &Reading, target: u32) -> Vec<Gem> {
    let mut levels = r
        .progress
        .levels
        .iter()
        .filter(|(_, req)| req.get("level").is_some_and(|v| *v <= target as f64))
        .filter_map(|(n, req)| Some((n.parse::<u32>().ok()?, req)))
        .collect::<Vec<_>>();
    levels.sort_by_key(|(n, _)| *n);
    let ready = levels.iter().rev().find(|(_, req)| {
        ATTRIBUTES.iter().all(|k| {
            req.get(*k).copied().unwrap_or_default() <= r.stats.stat(k).unwrap_or_default()
        })
    });
    levels
        .iter()
        .take(1)
        .chain(ready)
        .chain(levels.iter().rev().take(2))
        .map(|(level, _)| *level)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|level| Gem {
            level,
            ..Default::default()
        })
        .collect()
}
fn default_supports(r: &Reading) -> Vec<Choice> {
    let list = &r.progress.supports;
    let mut names = [
        "Rapid Attacks I",
        "Rapid Casting I",
        "Brutality I",
        "Close Combat I",
        "Efficiency I",
        "Fire Attunement",
        "Lightning Attunement",
        "Cold Attunement",
        "Heightened Accuracy I",
    ]
    .into_iter()
    .filter(|n| list.contains_key(*n))
    .collect::<Vec<_>>();
    if names.is_empty() {
        names.extend(list.keys().map(String::as_str));
        names.sort_by_key(|n| list[*n].tier);
    }
    names
        .into_iter()
        .take(6)
        .map(|n| Choice {
            name: n.into(),
            ..Default::default()
        })
        .collect()
}
fn default_paths(r: &Reading) -> Vec<Node> {
    let p = &r.progress;
    let mut rows = p
        .paths
        .iter()
        .filter_map(|(key, path)| {
            let node = p.nodes.get(key)?;
            let text = node.effect.to_lowercase();
            let relevant = p
                .tags
                .keys()
                .map(String::as_str)
                .chain(["movement speed", "maximum life", "defences"])
                .any(|k| text.contains(k));
            Some((
                !node.notable,
                !relevant,
                path.route.len(),
                key.parse::<u32>().ok()?,
            ))
        })
        .collect::<Vec<_>>();
    rows.sort();
    let mut nearby = rows.clone();
    nearby.sort_by_key(|r| (r.2, r.3));
    let mut seen = BTreeSet::new();
    rows.iter()
        .take(5)
        .chain(nearby.iter().take(2))
        .chain(rows.iter().skip(5))
        .filter(|r| seen.insert(r.3))
        .map(|r| Node {
            id: r.3,
            attribute: None,
        })
        .collect()
}
fn desired(r: &Reading, target: u32) -> &'static str {
    let mut best = ("strength", f64::NEG_INFINITY);
    for k in ATTRIBUTES {
        let req = r
            .progress
            .levels
            .values()
            .filter(|m| m.get("level").is_some_and(|v| *v <= target as f64))
            .filter_map(|m| m.get(k))
            .copied()
            .fold(0., f64::max);
        let margin = req - r.stats.stat(k).unwrap_or_default();
        if margin > best.1 {
            best = (k, margin)
        }
    }
    best.0
}
pub fn extra(
    o: &Choices,
    r: Option<&Reading>,
    main: Option<&Skill>,
    target: u32,
) -> Result<Vec<Step>> {
    let mut steps = vec![];
    let p = r.map(|v| &v.progress);
    for g in o
        .gems
        .clone()
        .unwrap_or_else(|| r.map(|a| default_gems(a, target)).unwrap_or_default())
    {
        let mut step = Step::new(
            Change::Gem(g.level),
            main.map_or_else(|| "Primary skill".into(), |m| m.name.clone()),
            payment(g.owned, &g.price)?,
        );
        if let Some(req) = p.and_then(|p| p.levels.get(&g.level.to_string())) {
            step.requires = req.clone()
        } else if p.is_some() || main.is_some_and(|m| m.level >= g.level) {
            step.issue = Some("No supported upgrade at this base gem level.".into())
        }
        step.details = json!({"previous_level":main.map(|m|m.level),"material":format!("Level {} Uncut Skill Gem",g.level)});
        steps.push(step)
    }
    for g in o
        .supports
        .clone()
        .unwrap_or_else(|| r.map(default_supports).unwrap_or_default())
    {
        let support = p.and_then(|p| {
            p.supports
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&g.name))
        });
        let name = support.map_or_else(|| g.name.clone(), |(k, _)| k.clone());
        let mut step = Step::new(
            Change::Support(support.map(|(_, v)| Box::new(v.clone()))),
            name,
            payment(g.owned, &g.price)?,
        );
        if let Some((_, support)) = support {
            step.requires
                .insert("level".into(), support.level.unwrap_or_default() as f64);
            step.details["description"] = json!(support.description)
        } else if p.is_some() {
            step.issue = Some("Unsupported, incompatible or ambiguous support.".into())
        }
        steps.push(step)
    }
    for n in o
        .passives
        .clone()
        .unwrap_or_else(|| r.map(default_paths).unwrap_or_default())
    {
        let route = p.and_then(|p| p.paths.get(&n.id.to_string()));
        let mut path = vec![];
        if let (Some(r), Some(route)) = (r, route) {
            for id in &route.route {
                let node = r
                    .progress
                    .nodes
                    .get(&id.to_string())
                    .context("Missing path node")?;
                let attribute = node.attribute.then(|| {
                    n.attribute
                        .clone()
                        .unwrap_or_else(|| desired(r, target).into())
                });
                let mut name = attribute.clone().unwrap_or_else(|| node.name.clone());
                if let Some(c) = name.get_mut(0..1) {
                    c.make_ascii_uppercase()
                }
                path.push(Point {
                    id: *id,
                    name,
                    effect: node.effect.clone(),
                    attribute,
                });
            }
            ensure!(
                path.last().is_some_and(|node| node.id == n.id),
                "Unexpected end of passive path"
            )
        }
        let name = path
            .last()
            .map_or_else(|| format!("Passive {}", n.id), |v| v.name.clone());
        let mut step = Step::new(
            Change::Passive {
                target: n.id,
                root: route.map(|v| v.root),
                path,
            },
            name,
            Some(Amounts::new()),
        );
        if route.is_none() && p.is_some() {
            step.issue = Some("Already allocated, unreachable or outside ordinary paths.".into())
        }
        steps.push(step);
    }
    Ok(steps)
}
