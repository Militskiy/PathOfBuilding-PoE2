//! Opt-in instructions for the next observed action. No item or ledger mutation.
//! Recovery takes priority over additions, including at the final slot.
use super::{
    Counts, DIVINE, Goals, Grade, Intent, Item, Method, Modifier, Orb, Proof, REPLACEMENT, Rarity,
    Request, Roll, Side, Status, alias, omen, one, recipe,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

pub const LOCK: &str = "Hinekora's Lock";
pub const ANNUL: &str = "Orb of Annulment";
pub const FRACTURE: &str = "Fracturing Orb";
pub const ECHO: &str = "Omen of Abyssal Echoes";
pub const LIGHT: &str = "Omen of Light";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Aim {
    #[default]
    Auto,
    Any,
    Prefix,
    Suffix,
}
impl Aim {
    pub fn side(self) -> Option<Side> {
        match self {
            Self::Prefix => Some(Side::Prefix),
            Self::Suffix => Some(Side::Suffix),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Any => "No Omen",
            Self::Prefix => "Prefix",
            Self::Suffix => "Suffix",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Finale {
    #[default]
    Preserved,
    Ancient,
    Exalt,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Strategy {
    pub risk: bool,
    /// A separately selected unprotected starting line. Never inferred from a failed goal.
    pub replace: Option<String>,
    pub grade: Grade,
    pub aim: Aim,
    pub final_slot: Finale,
    pub fracture: bool,
    pub lock: bool,
    pub allow_combined: bool,
    pub reroll: bool,
    pub echo: bool,
}
impl Strategy {
    pub fn reset_once(&mut self) {
        self.replace = None;
        self.fracture = false;
        self.lock = false;
        self.reroll = false;
        self.echo = false;
        self.allow_combined = false;
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Phase {
    #[default]
    Work,
    OpeningMiss,
    Inspect,
    GoodPreview,
    BadPreview,
    Reveal,
    SecondReveal,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct State {
    pub phase: Phase,
    pub miss: Option<String>,
    pub replacements: u32,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum Operation {
    Forced { material: String, method: Method },
    Roll(Roll),
    Strip { side: Side, id: String },
    Restart,
    Fracture,
    Lock,
    Inspect,
    AnnulPreview,
    Divine,
    Bone { ancient: bool },
    Well,
    Echo,
    Light,
}
fn bone(ancient: bool) -> &'static str {
    if ancient {
        "Ancient Jawbone"
    } else {
        "Preserved Jawbone"
    }
}
impl Operation {
    pub fn title(&self) -> String {
        match self {
            Self::Forced { material, .. } => format!("Apply {material}"),
            Self::Roll(r) => format!("Use {}", r.name()),
            Self::Strip { .. } => "Remove the only unwanted modifier on this side".into(),
            Self::Restart => "Set the missed item aside and use a matching fresh base".into(),
            Self::Fracture => "Fracture one random eligible modifier".into(),
            Self::Lock => "Apply Hinekora's Lock for a preview".into(),
            Self::Inspect => "Inspect the ordinary Annulment preview without applying it".into(),
            Self::AnnulPreview => "Apply the verified ordinary Annulment".into(),
            Self::Divine => "Clear the bad preview with a verified value reroll".into(),
            Self::Bone { ancient } => format!("Desecrate with one {}", bone(*ancient)),
            Self::Well => "At the Well of Souls, inspect the offered modifiers".into(),
            Self::Echo => "Reroll the offers once with Abyssal Echoes".into(),
            Self::Light => "Clear only the marked desecrated miss".into(),
        }
    }
    pub fn materials(&self) -> Counts {
        match self {
            Self::Forced { material, .. } => one(material),
            Self::Roll(r) => r.materials(),
            Self::Strip { side, .. } => [(omen(*side, "Annulment"), 1), (ANNUL.into(), 1)].into(),
            Self::Restart => one(REPLACEMENT),
            Self::Fracture => one(FRACTURE),
            Self::Lock => one(LOCK),
            Self::Inspect | Self::Well => Counts::new(),
            Self::AnnulPreview => one(ANNUL),
            Self::Divine => one(DIVINE),
            Self::Bone { ancient } => one(bone(*ancient)),
            Self::Echo => one(ECHO),
            Self::Light => [(LIGHT.into(), 1), (ANNUL.into(), 1)].into(),
        }
    }
    pub fn needs_highlight(&self) -> bool {
        matches!(self, Self::Strip { .. } | Self::Light | Self::AnnulPreview)
            || matches!(self,Self::Roll(r) if r.remove.is_some())
    }
    pub fn accepts_modifier(&self) -> bool {
        matches!(
            self,
            Self::Roll(_)
                | Self::Well
                | Self::Fracture
                | Self::Forced {
                    method: Method::Promote | Method::Upgrade,
                    ..
                }
        )
    }
}
pub fn can_fracture(item: &Item, state: &State, goals: &Goals) -> bool {
    item.rarity == Rarity::Rare
        && (4..=5).contains(&item.affixes.len())
        && !item.fractured()
        && !item.marked()
        && state.miss.is_none()
        && state.phase == Phase::Work
        && item.affixes.iter().all(|l| {
            goals.intent(l) == Intent::Keep && goals.hard().any(|g| !g.total && g.matches_line(l))
        })
}
pub fn can_bone(item: &Item, state: &State, goals: &Goals) -> bool {
    if item.rarity != Rarity::Rare
        || item.affixes.len() != 5
        || item.full()
        || item.marked()
        || state.miss.is_some()
        || state.phase != Phase::Work
        || !(item.spec.tags.iter().any(|s| s == "weapon") || item.spec.class == "Quiver")
        || item.affixes.iter().any(|l| goals.intent(l) != Intent::Keep)
    {
        return false;
    }
    // A free suffix cannot accept a missing prefix. Never use a Jawbone
    // to try to replace an occupied group or consume a reserved slot.
    let mut missing = goals.hard().filter(|g| !g.met(item));
    let Some(goal) = missing.next() else {
        return false;
    };
    !goal.total
        && goal.tier.is_some()
        && missing.next().is_none()
        && super::eligible(item, None, 0)
            .into_iter()
            .any(|m| goal.possible(m) && item.open(m.side) > goals.free(m.side))
}
pub fn wanted_side(item: &Item, goals: &Goals) -> Option<Side> {
    [Side::Prefix, Side::Suffix].into_iter().find(|&side| {
        goals
            .hard()
            .any(|g| !g.met(item) && g.definition(item).is_ok_and(|m| m.side == side))
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repair {
    Side(Side),
    Lowest,
    Combined(Side),
    Tied,
    Blocked,
}
/// This classification is shared with rehearsal. It deliberately does not break ties.
pub fn repair<'a>(
    rarity: Rarity,
    live: impl Iterator<Item = &'a Modifier>,
    bad: &Modifier,
) -> Repair {
    let mut same = false;
    let mut unique = true;
    let mut side_unique = true;
    for m in live.filter(|m| m.id != bad.id) {
        if m.level <= bad.level {
            unique = false
        }
        if m.side == bad.side {
            same = true;
            if m.level <= bad.level {
                side_unique = false
            }
        }
    }
    if !same {
        Repair::Side(bad.side)
    } else if rarity != Rarity::Rare {
        Repair::Blocked
    } else if unique {
        Repair::Lowest
    } else if side_unique {
        Repair::Combined(bad.side)
    } else {
        Repair::Tied
    }
}

pub fn missing(item: &Item, goals: &Goals) -> Vec<String> {
    goals
        .hard()
        .filter(|g| !g.met(item))
        .map(|g| g.label(item))
        .collect()
}
fn divine_allowed(item: &Item, goals: &Goals, original: &[super::Line]) -> bool {
    original.iter().all(|line| {
        line.fractured
            || line.modifier.effect.is_empty()
            || super::ranges(&line.modifier.effect)
                .iter()
                .all(|v| v.fixed())
    }) && goals.hard().all(|g| g.roll.is_none())
        && !item.marked()
        && item
            .affixes
            .iter()
            .any(|l| !l.fractured && super::ranges(&l.modifier.effect).iter().any(|v| !v.fixed()))
}
/// Check all ordinary tiers before deciding whether to leave Magic.
pub(super) fn can_augment_toward(item: &Item, goals: &Goals) -> bool {
    if item.rarity != Rarity::Magic || item.full() || item.affixes.is_empty() {
        return false;
    }
    let roll = Roll::new(Orb::Augmentation, Grade::Ordinary);
    roll.pool(item)
        .is_ok_and(|rows| rows.iter().any(|m| roll.accepts(item, goals, m)))
}
pub fn next(
    item: &Item,
    req: &Request,
    proof: &Proof,
    state: &State,
    original: &[super::Line],
) -> Result<Operation> {
    let s = &req.strategy;
    let goals = &req.goals;
    ensure!(
        proof.status != Status::Incomplete,
        "Resolve the incomplete input or rule check before planning a spend."
    );
    ensure!(
        proof.status != Status::Conflicting,
        "Resolve the target conflicts first."
    );
    if state.phase == Phase::Work && state.miss.is_none() {
        if proof.status == Status::Satisfied {
            bail!("All required targets are met. Stop here.")
        }
        if let Some(plan) = &proof.selected
            && let Some(material) = &plan.proof.root.operation
        {
            let recipe = recipe::legal(item, goals, material)?;
            return Ok(Operation::Forced {
                material: material.clone(),
                method: recipe.method,
            });
        }
    }
    ensure!(
        s.risk,
        "No guaranteed route selected. Enable risky planning to see random attempts and recovery."
    );
    ensure!(
        goals.hard().next().is_some(),
        "Choose a required modifier before using a random route."
    );
    match state.phase {
        Phase::OpeningMiss => {
            ensure!(
                item.rarity == Rarity::Magic && item.affixes.len() == 1 && state.miss.is_some(),
                "Only a recorded opening miss may start again."
            );
            return Ok(Operation::Restart);
        }
        Phase::Inspect => return Ok(Operation::Inspect),
        Phase::GoodPreview => return Ok(Operation::AnnulPreview),
        Phase::BadPreview => {
            ensure!(
                s.reroll,
                "Bad preview. Stop without using the Annulment. A verified Divine reroll can clear the preview if every unlocked value may change."
            );
            ensure!(
                divine_allowed(item, goals, original),
                "Reroll could change a protected starting value or a numeric goal. Stop here."
            );
            return Ok(Operation::Divine);
        }
        Phase::Reveal | Phase::SecondReveal => {
            ensure!(
                item.rarity == Rarity::Rare && item.affixes.len() == 5 && !item.marked(),
                "Unexpected state at the Well of Souls."
            );
            if s.echo {
                ensure!(
                    state.phase == Phase::Reveal,
                    "The one repeat offer has been used."
                );
                return Ok(Operation::Echo);
            }
            return Ok(Operation::Well);
        }
        Phase::Work => (),
    }
    if let Some(id) = &state.miss {
        let bad = item
            .affixes
            .iter()
            .find(|l| l.modifier.id == *id)
            .context("The unwanted modifier changed. Recheck the item.")?;
        ensure!(
            !bad.fractured && goals.intent(bad) != Intent::Keep,
            "The unwanted line is protected. Stop here."
        );
        if bad.marked {
            ensure!(
                item.affixes.iter().filter(|l| l.marked).count() == 1,
                "Cannot isolate a desecrated miss."
            );
            return Ok(Operation::Light);
        }
        ensure!(
            !item.marked(),
            "Another desecrated modifier is present. Verify removal rules."
        );
        if s.lock {
            return Ok(Operation::Lock);
        }
        match repair(
            item.rarity,
            item.affixes
                .iter()
                .filter(|l| !l.fractured)
                .map(|l| &l.modifier),
            &bad.modifier,
        ) {
            Repair::Side(side) => {
                return Ok(Operation::Strip {
                    side,
                    id: id.clone(),
                });
            }
            Repair::Lowest | Repair::Combined(_) => {
                let mut roll = Roll::new(Orb::Chaos, s.grade);
                roll.remove = Some(id.clone());
                let global = item
                    .affixes
                    .iter()
                    .filter(|l| !l.fractured && l.modifier.id != *id)
                    .all(|l| l.modifier.level > bad.modifier.level);
                if !global {
                    ensure!(
                        s.allow_combined,
                        "Only a side-specific minimum isolates this line. Whittling with Erasure has simulator evidence only. Stop unless the game highlights just the unwanted line, or use a Lock preview."
                    );
                    roll.erasure = Some(bad.modifier.side);
                }
                return Ok(Operation::Roll(roll));
            }
            Repair::Tied => bail!(
                "The unwanted line is tied or above another removable modifier on its side. Stop. Only a verified Hinekora's Lock preview can justify removal here."
            ),
            Repair::Blocked => {
                bail!("No safe removal on this Magic item. Stop and review the locks.")
            }
        }
    }
    ensure!(
        !item.marked(),
        "The remaining desecrated modifier prevents this ordinary route."
    );
    ensure!(
        goals.final_rarity.is_none_or(|v| match item.rarity {
            Rarity::Normal => v >= Rarity::Magic,
            Rarity::Magic if can_augment_toward(item, goals) => v >= Rarity::Magic,
            _ => v == Rarity::Rare,
        }),
        "The next operation violates the final rarity constraint."
    );
    if s.fracture {
        ensure!(
            can_fracture(item, state, goals),
            "Fracture requires four or five accepted fracturable lines and no existing fracture, miss or mark."
        );
        return Ok(Operation::Fracture);
    }
    let orb = match item.rarity {
        Rarity::Normal => Orb::Transmutation,
        Rarity::Magic if can_augment_toward(item, goals) => Orb::Augmentation,
        Rarity::Magic if !item.affixes.is_empty() => Orb::Regal,
        Rarity::Magic => bail!("This Magic item needs a verified opening modifier."),
        Rarity::Rare if item.full() => {
            bail!("This Rare is full. No automatic removal of an existing line.")
        }
        Rarity::Rare => {
            if s.final_slot != Finale::Exalt && can_bone(item, state, goals) {
                let ancient = s.final_slot == Finale::Ancient;
                ensure!(
                    !ancient || item.item_level >= 40,
                    "Ancient Jawbone requires a level-40 or higher base in this scope."
                );
                return Ok(Operation::Bone { ancient });
            }
            Orb::Exalted
        }
    };
    let mut roll = Roll::new(orb, s.grade);
    if matches!(orb, Orb::Exalted | Orb::Regal) {
        roll.side = if s.aim == Aim::Auto
            && orb == Orb::Exalted
            && item.open(Side::Prefix) > 0
            && item.open(Side::Suffix) > 0
        {
            wanted_side(item, goals)
        } else {
            s.aim.side()
        };
        if let Some(side) = roll.side {
            ensure!(
                orb == Orb::Regal || item.open(side) > 0,
                "The selected side is full. Remove its Omen."
            );
        }
    }
    let rows = roll.pool(item)?;
    ensure!(
        rows.iter().any(|m| roll.accepts(item, goals, m)),
        "This grade or side cannot add a needed modifier. Try another grade, side or a new explicit target."
    );
    if orb.resulting() == Rarity::Rare || goals.final_rarity == Some(Rarity::Magic) {
        let basis = roll.prepared(item)?;
        for side in [Side::Prefix, Side::Suffix] {
            ensure!(
                basis.open(side) > goals.free(side) || !rows.iter().any(|m| m.side == side),
                "The addition can use reserved space. Choose a permitted side or revise the reservation."
            );
        }
    }
    Ok(Operation::Roll(roll))
}
pub fn wanted(item: &Item, goals: &Goals, m: &Modifier) -> bool {
    goals
        .hard()
        .filter(|g| !g.met(item))
        .any(|g| !g.total && alias(&g.family) == m.family && g.possible(m))
}
