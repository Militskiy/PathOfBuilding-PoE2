use super::{Interval, Item, Line, Modifier, Rarity, SWORD, Side, alias, library, ranges};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Intent {
    #[default]
    Keep,
    Improve,
    Replace,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Goal {
    pub family: String,
    pub tier: Option<u32>,
    pub component: usize,
    pub roll: Option<f64>,
    pub exact: bool,
    pub total: bool,
    pub preferred: bool,
}
impl Goal {
    pub fn tier(family: &str, tier: u32) -> Self {
        Self {
            family: alias(family).into(),
            tier: Some(tier),
            ..Default::default()
        }
    }
    pub fn minimum(family: &str, min: f64) -> Self {
        Self {
            family: alias(family).into(),
            roll: Some(min),
            ..Default::default()
        }
    }
    pub fn definition(&self, item: &Item) -> Result<&'static Modifier> {
        library().tier(&item.base, &self.family, self.tier.unwrap_or(1))
    }
    pub fn validate(&self, item: &Item) -> Result<()> {
        let m = self.definition(item)?;
        ensure!(
            !self.total || self.tier.is_none() && self.roll.is_some(),
            "Tier targets require an explicit modifier. Select a numeric target for a total."
        );
        ensure!(!self.exact || self.roll.is_some(), "Enter an exact roll");
        ensure!(
            self.roll
                .is_none_or(|v| v.is_finite() && v.abs() <= 1_000_000.),
            "Invalid target value"
        );
        ensure!(
            self.roll.is_none() || self.component < ranges(&m.effect).len(),
            "Choose an existing roll component"
        );
        Ok(())
    }
    pub fn possible(&self, m: &Modifier) -> bool {
        if alias(&self.family) != m.family || self.tier.is_some_and(|t| t != m.tier) {
            return false;
        }
        let Some(n) = self.roll else { return true };
        let limits = ranges(&m.effect);
        let Some(r) = limits.get(self.component) else {
            return false;
        };
        if !self.exact {
            return r.high >= n;
        }
        let mut v = limits.iter().map(|r| r.low).collect::<Vec<_>>();
        v[self.component] = n;
        super::render(&m.effect, &v).is_ok()
    }
    pub fn label(&self, item: &Item) -> String {
        let name = self
            .definition(item)
            .map(|m| {
                if self.tier.is_some() {
                    m.effect.replace('\n', " & ")
                } else {
                    super::model::TOKEN
                        .replace_all(&m.effect, "#")
                        .replace('\n', " & ")
                }
            })
            .unwrap_or_else(|_| self.family.clone());
        let priority = if self.preferred {
            "Preferred"
        } else {
            "Required"
        };
        let scope = if self.total { "item total" } else { "explicit" };
        let tier = self.tier.map_or(String::new(), |n| format!("T{n} "));
        let value = self.roll.map_or(String::new(), |n| {
            format!(
                " · value {} {} {n}",
                self.component + 1,
                if self.exact { "=" } else { "≥" }
            )
        });
        format!("{priority} · {scope} · {tier}{name}{value}")
    }
    pub fn matches_line(&self, line: &Line) -> bool {
        alias(&self.family) == line.modifier.family
            && self.tier.is_none_or(|t| t == line.modifier.tier)
            && self.roll.is_none_or(|n| {
                line.bounds(self.component).is_some_and(|r| {
                    if self.exact {
                        r.fixed() && r.low == n
                    } else {
                        r.low >= n
                    }
                })
            })
    }
    pub fn contributors(&self, item: &Item) -> Vec<(String, Interval)> {
        if !self.total {
            return item
                .line(&self.family)
                .and_then(|l| l.bounds(self.component).map(|r| (l.modifier.id.clone(), r)))
                .into_iter()
                .collect();
        }
        let Ok(reference) = self.definition(item) else {
            return vec![];
        };
        let Some((stat, index)) = stat_key(&reference.effect, self.component) else {
            return vec![];
        };
        let mut terms = vec![];
        let mut add = |id: String, template: &str, rolls: Option<&[f64]>| {
            for (i, bounds) in ranges(template).into_iter().enumerate() {
                if let Some((key, n)) = stat_key(template, i)
                    && n == index
                    && additive(&stat, &key)
                {
                    let span = rolls
                        .and_then(|v| v.get(i))
                        .copied()
                        .map(Interval::point)
                        .unwrap_or(bounds);
                    terms.push((id.clone(), span));
                }
            }
        };
        for l in &item.affixes {
            add(
                l.modifier.id.clone(),
                &l.modifier.effect,
                l.rolls.as_deref(),
            );
        }
        for line in &item.implicits {
            add("Implicit".into(), line, None)
        }
        for socket in &item.sockets {
            if let Some(effect) = super::recipe::socket_effect(item, socket) {
                add(socket.clone(), effect, None)
            }
        }
        terms
    }
    pub fn value(&self, item: &Item) -> Option<Interval> {
        self.contributors(item)
            .into_iter()
            .map(|(_, v)| v)
            .reduce(|a, b| Interval {
                low: a.low + b.low,
                high: a.high + b.high,
            })
    }
    pub fn met(&self, item: &Item) -> bool {
        if self.total {
            self.value(item).zip(self.roll).is_some_and(|(r, n)| {
                if self.exact {
                    r.fixed() && r.low == n
                } else {
                    r.low >= n
                }
            })
        } else {
            item.line(&self.family)
                .is_some_and(|l| self.matches_line(l))
        }
    }
}

fn stat_key(effect: &str, mut component: usize) -> Option<(String, usize)> {
    for line in effect.lines() {
        let n = ranges(line).len();
        if component < n {
            return Some((
                super::model::TOKEN
                    .replace_all(line, "#")
                    .to_ascii_lowercase(),
                component,
            ));
        }
        component -= n;
    }
    None
}
pub(super) fn contributes(reference: &str, index: usize, effect: &str) -> bool {
    let Some((stat, k)) = stat_key(reference, index) else {
        return false;
    };
    (0..ranges(effect).len())
        .any(|i| stat_key(effect, i).is_some_and(|(key, n)| k == n && additive(&stat, &key)))
}
fn additive(stat: &str, key: &str) -> bool {
    stat == key
        || (matches!(
            stat,
            "+#% to fire resistance" | "+#% to cold resistance" | "+#% to lightning resistance"
        ) && key == "+#% to all elemental resistances")
        || (matches!(
            stat,
            "+# to strength" | "+# to dexterity" | "+# to intelligence"
        ) && key == "+# to all attributes")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Goals {
    pub targets: Vec<Goal>,
    /// Keys are exact starting modifier IDs. Unspecified entries default to Keep.
    pub changes: BTreeMap<String, Intent>,
    pub allow_sockets: bool,
    pub final_rarity: Option<Rarity>,
    pub free_prefixes: u8,
    pub free_suffixes: u8,
}
impl Default for Goals {
    fn default() -> Self {
        Self {
            targets: vec![],
            changes: BTreeMap::new(),
            allow_sockets: true,
            final_rarity: None,
            free_prefixes: 0,
            free_suffixes: 0,
        }
    }
}
impl Goals {
    pub fn sword() -> Self {
        Self {
            targets: SWORD.map(|k| Goal::tier(k, 1)).to_vec(),
            ..Default::default()
        }
    }
    pub fn boots(life: u32) -> Self {
        let mut fire = Goal::minimum("fire", 34.);
        fire.total = true;
        Self {
            targets: vec![Goal::minimum("life", life as f64), fire],
            ..Default::default()
        }
    }
    pub fn for_example(which: &str) -> Self {
        match which {
            "sword73" | "sword82" => Self::sword(),
            "one-exalt" => Self {
                targets: vec![Goal::tier("speed", 1)],
                ..Default::default()
            },
            _ => Self::boots(80),
        }
    }
    pub fn intent(&self, l: &Line) -> Intent {
        if l.fractured {
            Intent::Keep
        } else {
            self.changes
                .get(&l.modifier.id)
                .copied()
                .unwrap_or_default()
        }
    }
    pub fn hard(&self) -> impl Iterator<Item = &Goal> {
        self.targets.iter().filter(|g| !g.preferred)
    }
    pub fn validate(&self, item: &Item) -> Result<()> {
        ensure!(self.targets.len() <= 24, "Select up to 24 targets");
        ensure!(
            self.free_prefixes <= 5 && self.free_suffixes <= 5,
            "A supported side has at most five slots"
        );
        for goal in &self.targets {
            goal.validate(item)?;
        }
        for (id, intent) in &self.changes {
            let line = item
                .affixes
                .iter()
                .find(|l| l.modifier.id == *id)
                .context("The protected affix list changed. Review the current item.")?;
            ensure!(
                !line.fractured || *intent == Intent::Keep,
                "A fractured modifier must be kept"
            );
            if *intent == Intent::Improve {
                ensure!(
                    self.hard().any(|g| !g.total
                        && alias(&g.family) == line.modifier.family
                        && g.roll.is_some()),
                    "For Improve, add a required explicit minimum for that modifier"
                );
            }
        }
        Ok(())
    }
    pub fn free(&self, side: Side) -> usize {
        usize::from(match side {
            Side::Prefix => self.free_prefixes,
            Side::Suffix => self.free_suffixes,
        })
    }
    pub fn met(&self, item: &Item) -> bool {
        self.hard().all(|g| g.met(item))
            && self.final_rarity.is_none_or(|v| v == item.rarity)
            && [Side::Prefix, Side::Suffix]
                .into_iter()
                .all(|s| item.open(s) >= self.free(s))
    }
    pub fn protected(&self, item: &Item) -> Vec<Line> {
        item.affixes
            .iter()
            .filter(|l| self.intent(l) == Intent::Keep)
            .cloned()
            .collect()
    }
    pub fn conditions(&self, item: &Item) -> Vec<Condition> {
        let mut out = vec![];
        if let Some(target) = self.final_rarity {
            out.push(Condition {
                name: format!("Final rarity · {}", target.label()),
                met: item.rarity == target,
            });
        }
        for side in [Side::Prefix, Side::Suffix] {
            let count = self.free(side);
            if count > 0 {
                out.push(Condition {
                    name: format!("{} slots to leave open · {count}", side.label()),
                    met: item.open(side) >= count,
                });
            }
        }
        out
    }
    pub fn eligibility(&self, item: &Item) -> Vec<Eligibility> {
        self.targets
            .iter()
            .map(|g| {
                let d = g.definition(item).ok();
                let met = g.met(item);
                let min_level = (!g.total)
                    .then(|| {
                        item.pool()
                            .iter()
                            .filter(|m| g.possible(m))
                            .map(|m| m.level)
                            .min()
                    })
                    .flatten();
                let allowed = g.total || min_level.is_some_and(|n| n <= item.item_level);
                let blocked = (!g.total && !met)
                    .then(|| {
                        d.and_then(|m| {
                            item.affixes
                                .iter()
                                .find(|l| l.modifier.conflicts(m))
                                .map(|l| l.modifier.id.clone())
                        })
                    })
                    .flatten();
                Eligibility {
                    target: g.clone(),
                    name: g.label(item),
                    met,
                    allowed,
                    min_level,
                    blocked,
                    contributors: g.contributors(item),
                }
            })
            .collect()
    }
    pub fn conflicts(&self, item: &Item) -> Vec<String> {
        let mut issues = BTreeSet::new();
        let rarity = self.final_rarity.unwrap_or(Rarity::Rare);
        if rarity < item.rarity {
            issues.insert("The final rarity is lower than the starting rarity. Keep the current rarity or select a higher one.".into());
        }
        let mut needed = self
            .protected(item)
            .iter()
            .map(|l| (l.modifier.family.clone(), l.modifier.side))
            .collect::<BTreeMap<_, _>>();
        let mut prior = Vec::<&Goal>::new();
        for g in self.hard() {
            if g.total {
                continue;
            }
            let Ok(m) = g.definition(item) else { continue };
            let family = m.family.as_str();
            needed.insert(family.to_owned(), m.side);
            let effect = m.effect.replace('\n', " & ");
            if g.tier.is_some() && m.level > item.item_level && !g.met(item) {
                issues.insert(format!(
                    "T{} {} · {effect} needs ilvl {}. Lower the tier or use a different starting item.",
                    m.tier, m.name, m.level
                ));
            }
            if g.roll.is_some() {
                let possible = item
                    .pool()
                    .iter()
                    .any(|v| v.level <= item.item_level && g.possible(v));
                if !possible {
                    issues.insert(format!(
                        "No ordinary roll here satisfies {}. Check the range or item level.",
                        g.label(item)
                    ));
                }
            }
            for l in item
                .affixes
                .iter()
                .filter(|l| self.intent(l) == Intent::Keep && l.modifier.conflicts(m))
            {
                if !g.matches_line(l)
                    && (l.rolls.is_some()
                        || l.modifier.family != family
                        || g.tier.is_some_and(|t| t != l.modifier.tier)
                        || g.roll.is_some_and(|n| {
                            l.bounds(g.component)
                                .is_some_and(|r| r.high < n || g.exact && !r.contains(n))
                        }))
                {
                    issues.insert(format!("Keep on {} blocks {}. Change the target or explicitly permit a replacement.",l.modifier.name,g.label(item)));
                }
            }
            for p in &prior {
                if let Ok(other) = p.definition(item)
                    && other.conflicts(m)
                {
                    let tiers = p.tier.zip(g.tier).is_some_and(|(a, b)| a != b);
                    let roll = p.component == g.component
                        && p.roll
                            .zip(g.roll)
                            .is_some_and(|(a, b)| p.exact && a < b || g.exact && b < a);
                    if tiers || roll || other.family != family {
                        issues.insert(format!(
                            "These requirements conflict · {} and {}. Remove one of the targets.",
                            p.label(item),
                            g.label(item)
                        ));
                    }
                }
            }
            prior.push(g);
        }
        for s in [Side::Prefix, Side::Suffix] {
            if needed.values().filter(|v| **v == s).count() + self.free(s)
                > item.capacity_at(rarity, s)
            {
                issues.insert(format!(
                    "{} capacity exceeded. This base allows {} at {} rarity. Reduce reserved space or select fewer groups.",
                    s.label(),item.capacity_at(rarity,s),rarity.label()
                ));
            }
        }
        issues.into_iter().collect()
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Condition {
    pub name: String,
    pub met: bool,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Eligibility {
    pub target: Goal,
    pub name: String,
    pub met: bool,
    pub min_level: Option<u32>,
    pub allowed: bool,
    pub blocked: Option<String>,
    pub contributors: Vec<(String, Interval)>,
}
