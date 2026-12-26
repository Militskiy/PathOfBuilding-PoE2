//! Eligibility is independent of the weight model. An eligible modifier
//! is not automatically an equally likely modifier.
use super::{Counts, Goals, Item, Modifier, Rarity, Side, alias, one};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    clap::ValueEnum,
)]
pub enum Grade {
    Ordinary,
    Greater,
    #[default]
    Perfect,
}
impl Grade {
    pub const ALL: [Self; 3] = [Self::Ordinary, Self::Greater, Self::Perfect];
    pub fn label(self) -> &'static str {
        match self {
            Self::Ordinary => "Ordinary",
            Self::Greater => "Greater",
            Self::Perfect => "Perfect",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Orb {
    Transmutation,
    Augmentation,
    Regal,
    Exalted,
    Chaos,
}
impl Orb {
    pub fn name(self, grade: Grade) -> String {
        let name = match self {
            Self::Transmutation => "Orb of Transmutation",
            Self::Augmentation => "Orb of Augmentation",
            Self::Regal => "Regal Orb",
            Self::Exalted => "Exalted Orb",
            Self::Chaos => "Chaos Orb",
        };
        if grade == Grade::Ordinary {
            name.into()
        } else {
            format!("{} {name}", grade.label())
        }
    }
    pub fn floor(self, grade: Grade) -> u32 {
        match (self, grade) {
            (_, Grade::Ordinary) => 0,
            (Self::Transmutation | Self::Augmentation, Grade::Greater) => 44,
            (Self::Transmutation | Self::Augmentation, Grade::Perfect) => 70,
            (_, Grade::Greater) => 35,
            (_, Grade::Perfect) => 50,
        }
    }
    pub fn resulting(self) -> Rarity {
        match self {
            Self::Transmutation | Self::Augmentation => Rarity::Magic,
            _ => Rarity::Rare,
        }
    }
}
pub fn omen(side: Side, kind: &str) -> String {
    format!(
        "Omen of {} {kind}",
        if side == Side::Prefix {
            "Sinistral"
        } else {
            "Dextral"
        }
    )
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Roll {
    pub orb: Orb,
    pub grade: Grade,
    pub side: Option<Side>,
    pub remove: Option<String>,
    /// Restricts the selected removal only, never the incoming affix.
    pub erasure: Option<Side>,
}
impl Roll {
    pub fn new(orb: Orb, grade: Grade) -> Self {
        Self {
            orb,
            grade,
            side: None,
            remove: None,
            erasure: None,
        }
    }
    pub fn name(&self) -> String {
        self.orb.name(self.grade)
    }
    pub fn floor(&self) -> u32 {
        self.orb.floor(self.grade)
    }
    pub fn materials(&self) -> Counts {
        let mut v = one(&self.name());
        if let Some(side) = self.side {
            v.insert(
                omen(
                    side,
                    if self.orb == Orb::Regal {
                        "Coronation"
                    } else {
                        "Exaltation"
                    },
                ),
                1,
            );
        }
        if self.orb == Orb::Chaos {
            v.insert("Omen of Whittling".into(), 1);
            if let Some(side) = self.erasure {
                v.insert(omen(side, "Erasure"), 1);
            }
        }
        v
    }
    pub fn prepared(&self, item: &Item) -> Result<Item> {
        item.check_ready()?;
        ensure!(
            item.item_level >= self.floor(),
            "{} needs item level {} or higher. Choose another grade.",
            self.name(),
            self.floor()
        );
        ensure!(
            match self.orb {
                Orb::Transmutation => item.rarity == Rarity::Normal,
                Orb::Augmentation =>
                    item.rarity == Rarity::Magic && !item.affixes.is_empty() && !item.full(),
                Orb::Regal => item.rarity == Rarity::Magic,
                Orb::Exalted => item.rarity == Rarity::Rare && !item.full(),
                Orb::Chaos => item.rarity == Rarity::Rare && self.remove.is_some(),
            },
            "This currency cannot be applied in the current state."
        );
        ensure!(
            self.side.is_none() || matches!(self.orb, Orb::Exalted | Orb::Regal),
            "Incompatible Omen and orb"
        );
        ensure!(
            self.orb == Orb::Chaos || self.remove.is_none() && self.erasure.is_none(),
            "Only a Chaos operation can replace a modifier here"
        );
        let mut next = item.clone();
        if let Some(id) = &self.remove {
            let removed = next.remove(id)?;
            ensure!(
                !removed.marked
                    && self.erasure.is_none_or(|s| removed.modifier.side == s)
                    && next
                        .affixes
                        .iter()
                        .filter(
                            |l| !l.fractured && self.erasure.is_none_or(|s| s == l.modifier.side)
                        )
                        .all(|l| l.modifier.level > removed.modifier.level),
                "The requested modifier is not uniquely lowest among eligible removals."
            );
        }
        next.rarity = self.orb.resulting();
        Ok(next)
    }
    pub fn pool(&self, item: &Item) -> Result<Vec<&'static Modifier>> {
        let next = self.prepared(item)?;
        let rows = eligible(&next, self.side, self.floor());
        ensure!(
            !rows.is_empty(),
            "No eligible ordinary modifier on the chosen side. Check open slots, groups and item level."
        );
        Ok(rows)
    }
    pub fn accepts(&self, item: &Item, goals: &Goals, m: &Modifier) -> bool {
        if self.orb == Orb::Transmutation
            && m.side != Side::Prefix
            && goals
                .hard()
                .any(|g| !g.total && g.definition(item).is_ok_and(|d| d.side == Side::Prefix))
        {
            return false;
        }
        let mut same = goals
            .hard()
            .filter(|g| !g.total && alias(&g.family) == m.family)
            .peekable();
        if same.peek().is_some() {
            return same.all(|g| g.possible(m));
        }
        goals.hard().filter(|g| g.total && !g.met(item)).any(|g| {
            g.definition(item)
                .is_ok_and(|d| super::goals::contributes(&d.effect, g.component, &m.effect))
        })
    }
}
/// Apply the floor after removing unavailable families. If the floor alone
/// empties a family, retain its highest accessible level, including ties.
pub fn eligible(item: &Item, side: Option<Side>, floor: u32) -> Vec<&'static Modifier> {
    let mut list = Vec::new();
    let mut highest = BTreeMap::<&str, u32>::new();
    let prefix = item.open(Side::Prefix) > 0 && side != Some(Side::Suffix);
    let suffix = item.open(Side::Suffix) > 0 && side != Some(Side::Prefix);
    for m in item.pool() {
        if m.level > item.item_level
            || !(if m.side == Side::Prefix {
                prefix
            } else {
                suffix
            })
            || item.blocked(m)
        {
            continue;
        }
        highest
            .entry(&m.family)
            .and_modify(|v| *v = (*v).max(m.level))
            .or_insert(m.level);
        list.push(m);
    }
    list.retain(|m| m.level >= floor || highest[m.family.as_str()] == m.level);
    list
}
