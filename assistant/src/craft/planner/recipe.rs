//! Reviewed operations. Recognition of a material never implies its recipe is safe.
//! Each operation consumes one material with no pending Omen or companion effect.
use super::{ARTIFICER, Goals, Item, Line, Modifier, Rarity, library, ranges, socket_limit};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    Promote,
    Upgrade,
    Socket,
    Insert,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Recipe {
    pub method: Method,
    pub material: String,
    pub modifier: Option<String>,
    pub requires: String,
    pub effect: String,
    pub check: String,
    pub source: String,
    pub blocked: Option<String>,
}
impl Recipe {
    pub fn applies(&self) -> bool {
        self.blocked.is_none()
    }
    pub fn outcome(&self, item: &Item) -> Result<Item> {
        item.check_ready()?;
        ensure!(self.applies(), "This operation is unavailable");
        let mut next = item.clone();
        match self.method {
            Method::Upgrade => {
                bail!("A random upgrade requires an observed modifier. Check every branch.")
            }
            Method::Promote => {
                ensure!(item.rarity == Rarity::Magic, "Essence requires Magic");
                let m = library().modifier(
                    &item.base,
                    self.modifier
                        .as_deref()
                        .context("Unknown guaranteed effect")?,
                )?;
                ensure!(
                    m.level <= item.item_level && !item.blocked(m),
                    "Blocked Essence modifier"
                );
                next.rarity = Rarity::Rare;
                next.insert(Line::new(m, None)?)?;
            }
            Method::Socket => {
                ensure!(
                    armour(item) && item.sockets.len() < socket_limit(item),
                    "Socket unavailable"
                );
                next.sockets.push("empty".into());
            }
            Method::Insert => {
                ensure!(
                    socket_effect(item, &self.material).is_some(),
                    "Unverified insert"
                );
                let slot = next
                    .sockets
                    .iter_mut()
                    .find(|s| *s == "empty")
                    .context("No empty socket")?;
                *slot = self.material.clone();
            }
        }
        next.check_ready()?;
        Ok(next)
    }
}
fn armour(item: &Item) -> bool {
    matches!(
        item.spec.class.as_str(),
        "Boots" | "Helmet" | "Body Armour" | "Gloves"
    ) && item.spec.tags.iter().any(|t| t == "armour")
}
/// Use standard, unbonded armour effects only. Effects for weapons, another slot,
/// or a limited augment cannot be inferred from a similar name.
pub fn socket_effect(item: &Item, name: &str) -> Option<&'static str> {
    if !armour(item) {
        return None;
    }
    let a = library().augments.get(name)?;
    if !a.limit.is_null() {
        return None;
    }
    let [line] = a
        .effects
        .get("Armour")
        .or_else(|| a.effects.get("All"))?
        .as_slice()
    else {
        return None;
    };
    let allowed = [
        "% to Cold Resistance",
        "% to Fire Resistance",
        "% to Lightning Resistance",
        "% to Chaos Resistance",
        " to Strength",
        " to Intelligence",
        " to Dexterity",
        " to maximum Life",
        " to maximum Mana",
    ];
    if allowed.iter().any(|tail| {
        line.strip_suffix(tail)
            .and_then(|v| v.strip_prefix('+'))
            .is_some_and(|v| v.parse::<u32>().is_ok())
    }) {
        Some(line)
    } else {
        None
    }
}

const PROMOTION: &str = "Upgrades a Magic item to a Rare item, adding a guaranteed modifier";
pub(super) fn is_promotion(name: &str) -> bool {
    library().descriptions.get(name).map(String::as_str) == Some(PROMOTION)
}
fn promotion(item: &Item, name: &str, id: &str) -> Recipe {
    let source = library();
    let m = source.modifier(&item.base, id).ok();
    let blocked = if !is_promotion(name) {
        Some("Different operation. Removal, replacement and special Essence effects need separate verification.".into())
    } else if m.is_none() {
        Some(
            "A displayed family or special modifier has no single verified ordinary outcome here."
                .into(),
        )
    } else if item.rarity != Rarity::Magic {
        Some("Requires a Magic item.".into())
    } else if let Some(m) = m
        && item.blocked(m)
    {
        Some("An occupied modifier group conflicts with this addition.".into())
    } else if let Some(m) = m
        && item.count(m.side) >= item.capacity_at(Rarity::Rare, m.side)
    {
        Some("The base has no remaining slot on this side at Rare rarity.".into())
    } else if let Some(m) = m
        && m.level > item.item_level
    {
        Some(format!(
            "Outside the reviewed item-level range. Require ilvl {}+ for this modifier.",
            m.level
        ))
    } else if item.fractured() || item.marked() {
        Some(
            "Essence interactions with fractured or desecrated lines are outside the proof.".into(),
        )
    } else {
        None
    };
    let effect = m.map_or_else(
        || format!("Review mapping · {id}"),
        |m| format!("Promote to Rare and add {}", m.label()),
    );
    Recipe{method:Method::Promote,material:name.into(),modifier:Some(id.into()),requires:"Magic, compatible class and unoccupied modifier group. No active Omen.".into(),
       effect,check:"Verify Rare rarity, both original sides and the new modifier with its roll. Stop if anything else changed.".into(),
       source:format!("PoB2 Essence.lua · {id} · RePoE mods and currency text"),blocked}
}
fn add_socket(item: &Item, goals: &Goals) -> Recipe {
    let blocked = if !goals.allow_sockets {
        Some("New sockets are disabled.")
    } else if !armour(item) {
        Some("This socket proof covers ordinary boots, gloves, helmets and body armour.")
    } else if item.sockets.len() >= socket_limit(item) {
        Some("Normal socket limit reached.")
    } else if !library()
        .descriptions
        .get(ARTIFICER)
        .is_some_and(|v| v.contains("Adds an Augment Socket") && v.contains("Armour"))
    {
        Some("Review the current currency description.")
    } else {
        None
    };
    Recipe {
        method: Method::Socket,
        material: ARTIFICER.into(),
        modifier: None,
        requires: format!(
            "Ordinary armour with unused socket capacity ({}/{}). No active Omen.",
            item.sockets.len(),
            socket_limit(item)
        ),
        effect: "Create one empty augment socket.".into(),
        check: "Check that one empty socket appeared and every modifier stayed unchanged.".into(),
        source: "RePoE base items and reviewed armour socket limits".into(),
        blocked: blocked.map(str::to_string),
    }
}
fn insert(item: &Item, goals: &Goals, name: &str, effect: &str) -> Recipe {
    let blocked = if !goals.allow_sockets {
        Some("New socket inserts are disabled.")
    } else if !item.sockets.iter().any(|s| s == "empty") {
        Some("An empty socket is required.")
    } else {
        None
    };
    let level = library().augments[name].level;
    Recipe {
        method: Method::Insert,
        material: name.into(),
        modifier: None,
        requires: format!(
            "One empty armour socket. Check the character requirement of level {level} before equipping."
        ),
        effect: format!("{effect} from an insert. Existing affixes stay unchanged."),
        check:
            "Verify the inserted augment and its armour value. Do not replace an occupied socket."
                .into(),
        source: "RePoE augments · standard armour effect".into(),
        blocked: blocked.map(str::to_string),
    }
}
/// For rarity-only promotions, enumerate all eligible identities. We use the
/// independently checked roster, never the numerical weights or a sample.
pub(super) fn upgrade_roll(material: &str) -> Option<super::Roll> {
    for orb in [super::Orb::Transmutation, super::Orb::Regal] {
        for grade in super::Grade::ALL {
            if orb.name(grade) == material {
                return Some(super::Roll::new(orb, grade));
            }
        }
    }
    None
}
fn upgrade(item: &Item, goals: &Goals, roll: super::Roll) -> Recipe {
    let material = roll.name();
    let (from, description) = match roll.orb {
        super::Orb::Transmutation => (
            Rarity::Normal,
            "Upgrades a Normal item to a Magic item with 1 modifier",
        ),
        super::Orb::Regal => (
            Rarity::Magic,
            "Upgrades a Magic item to a Rare item, adding 1 modifier",
        ),
        _ => unreachable!(),
    };
    let blocked = if item.rarity != from || goals.final_rarity != Some(roll.orb.resulting()) {
        Some("Select a single upgrade to the next rarity.".into())
    } else if library().descriptions.get(&material).map(String::as_str) != Some(description) {
        Some("Currency description differs from the reviewed effect.".into())
    } else if item.fractured()
        || item.marked()
        || item.rarity == Rarity::Magic && item.affixes.is_empty()
    {
        Some("This state requires separate verification.".into())
    } else if super::weights::Model::for_item(item).is_none() {
        Some("An independently checked ordinary pool is required for this upgrade.".into())
    } else if let Err(e) = roll.pool(item) {
        Some(e.to_string())
    } else {
        None
    };
    Recipe{
        method:Method::Upgrade,material,modifier:None,blocked,
        requires:format!("{} item, at least ilvl {}. Use no Omen or other effect.",from.label(),roll.floor().max(1)),
        effect:format!("Upgrade to {}. One modifier is random. Every listed outcome must work.",roll.orb.resulting().label()),
        check:"Check the rarity, exact new modifier and tier. Keep all earlier rolls. Stop on any unlisted outcome.".into(),
        source:"RePoE currency description and complete ordinary tier roster. No weight assumptions.".into(),
    }
}
pub fn ingredients(item: &Item, goals: &Goals) -> Vec<Recipe> {
    let source = library();
    let mut list = Vec::new();
    for (name, classes) in &source.essences {
        if let Some(id) = classes.get(&item.spec.class) {
            list.push(promotion(item, name, id))
        }
    }
    if let Some(orb) = match (item.rarity, goals.final_rarity) {
        (Rarity::Normal, Some(Rarity::Magic)) => Some(super::Orb::Transmutation),
        (Rarity::Magic, Some(Rarity::Rare)) => Some(super::Orb::Regal),
        _ => None,
    } {
        for grade in super::Grade::ALL {
            list.push(upgrade(item, goals, super::Roll::new(orb, grade)));
        }
    }
    list.push(add_socket(item, goals));
    if armour(item) {
        for name in source.augments.keys() {
            if let Some(effect) = socket_effect(item, name) {
                list.push(insert(item, goals, name, effect))
            }
        }
    }
    list
}
/// Reconstruct eligibility from current state when replaying a certificate.
pub(super) fn legal(item: &Item, goals: &Goals, name: &str) -> Result<Recipe> {
    let recipe = if name == ARTIFICER {
        add_socket(item, goals)
    } else if let Some(id) = library()
        .essences
        .get(name)
        .and_then(|c| c.get(&item.spec.class))
    {
        promotion(item, name, id)
    } else if let Some(effect) = socket_effect(item, name) {
        insert(item, goals, name, effect)
    } else if let Some(roll) = upgrade_roll(name) {
        upgrade(item, goals, roll)
    } else {
        bail!("No reviewed rule for that material on this base")
    };
    ensure!(recipe.applies(), "The recipe prerequisites no longer hold");
    Ok(recipe)
}
pub(super) fn useful_rune(item: &Item, goals: &Goals, name: &str) -> bool {
    let Some(effect) = socket_effect(item, name) else {
        return false;
    };
    goals.hard().filter(|g| g.total && !g.met(item)).any(|g| {
        let Ok(reference) = g.definition(item) else {
            return false;
        };
        super::goals::contributes(&reference.effect, g.component, effect)
    })
}
pub(super) fn relevant(item: &Item, goals: &Goals, recipe: &Recipe) -> bool {
    match recipe.method {
        Method::Promote => {
            if goals.final_rarity == Some(Rarity::Rare)
                || [super::Side::Prefix, super::Side::Suffix]
                    .into_iter()
                    .any(|side| item.open(side) < goals.free(side))
            {
                return true;
            }
            let Some(m) = recipe
                .modifier
                .as_deref()
                .and_then(|id| library().modifier(&item.base, id).ok())
            else {
                return false;
            };
            goals.hard().filter(|g| !g.met(item)).any(|g| {
                if !g.total {
                    return super::alias(&g.family) == m.family;
                }
                g.definition(item)
                    .is_ok_and(|d| super::goals::contributes(&d.effect, g.component, &m.effect))
            })
        }
        // A random addition cannot be relied on to supply a missing
        // specific line. Existing requirements and any desired new slots
        // still have to survive every outcome, including the worst roll.
        Method::Upgrade => goals.hard().all(|g| g.met(item)),
        Method::Insert => useful_rune(item, goals, &recipe.material),
        Method::Socket => {
            !item.sockets.iter().any(|s| s == "empty")
                && goals.hard().any(|g| g.total && !g.met(item))
        }
    }
}
/// An ordinary effect is an interval. Split it before an observed roll can
/// affect a socket choice. No weights or assumptions of uniform rolls are used.
pub(super) fn successors(
    item: &Item,
    goals: &Goals,
    recipe: &Recipe,
) -> Result<Vec<(String, Item)>> {
    if recipe.method == Method::Upgrade {
        ensure!(
            recipe.applies() && relevant(item, goals, recipe),
            "Unsupported rarity upgrade"
        );
        let roll = upgrade_roll(&recipe.material).context("Unknown upgrade currency")?;
        let prepared = roll.prepared(item)?;
        let mut covered = vec![];
        for m in roll.pool(item)? {
            let mut next = prepared.clone();
            next.insert(Line::new(m, None)?)?;
            next.check_ready()?;
            covered.push((m.label(), next));
        }
        ensure!(!covered.is_empty(), "No complete upgrade outcomes");
        return Ok(covered);
    }
    let next = recipe.outcome(item)?;
    if recipe.method != Method::Promote {
        return Ok(vec![(recipe.effect.clone(), next)]);
    }
    let m: &Modifier = &next
        .affixes
        .last()
        .context("Missing promoted modifier")?
        .modifier;
    let intervals = ranges(&m.effect);
    let responsive = goals.targets.iter().any(|g| {
        g.total
            && g.definition(item)
                .is_ok_and(|d| super::goals::contributes(&d.effect, g.component, &m.effect))
    });
    if responsive
        && let [r] = intervals.as_slice()
        && !r.fixed()
    {
        ensure!(
            r.low.fract() == 0.
                && r.high.fract() == 0.
                && !m.effect.contains('.')
                && r.high - r.low < 128.,
            "Cannot enumerate every observed roll of this modifier."
        );
        return (r.low as i32..=r.high as i32)
            .map(|v| {
                let mut observed = next.clone();
                let line = observed.affixes.last_mut().unwrap();
                *line = Line::new(m, Some(vec![f64::from(v)]))?;
                Ok((line.effect(), observed))
            })
            .collect();
    }
    // A common continuation for the entire interval is conservative. Explicit
    // affixes cannot be improved later in this non-destructive action set.
    if responsive && intervals.iter().any(|r| !r.fixed()) {
        bail!("Adaptive plans for multiple variable components need verification.")
    }
    Ok(vec![(format!("All rolls · {}", m.label()), next)])
}
