//! Lazily constructed finite-state model. Nodes store only modifier indices,
//! never a journal or live build. A transition reuses the planner's policy.
use super::{Reason, Settings};
use crate::craft::planner::{
    Aim, Cancel, Finale, Intent, Item, Line, Operation, Orb, Phase, Proof, Rarity, Repair, Request,
    State, repair, route, weights::Model,
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, HashMap};

/// Stable ordering from the supplied two-hand reference for seed reproducibility.
const ORDER: [&str; 27] = [
    "LocalPhysicalDamagePercent",
    "LocalIncreasedPhysicalDamagePercentAndAccuracyRating",
    "LocalPhysicalDamage",
    "LocalIncreasedAttackSpeed",
    "GlobalIncreaseMeleeSkillGemLevelWeapon",
    "LocalCriticalStrikeChance",
    "IncreasedWeaponElementalDamagePercent",
    "LocalAccuracyRating",
    "LocalColdDamage",
    "LocalFireDamage",
    "LocalLightningDamage",
    "AdditionalFrenzyChargeChance",
    "ArmourBreak",
    "DamagingAilmentEffect",
    "Dexterity",
    "GloryOnKill",
    "LifeGainPerTargetLocal",
    "LifeGainedFromEnemyDeath",
    "LifeLeechLocalPermyriad",
    "LocalAttributeRequirements",
    "LocalCriticalStrikeMultiplier",
    "LocalLightRadiusAndAccuracy",
    "LocalStunDamageIncrease",
    "ManaGainedFromEnemyDeath",
    "ManaLeechLocalPermyriad",
    "MaximumRage",
    "Strength",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Key {
    rarity: Rarity,
    mods: Vec<usize>,
    miss: Option<usize>,
    failed_opening: bool,
    first: bool,
}
impl Key {
    fn failed() -> Self {
        Self {
            failed_opening: true,
            ..Default::default()
        }
    }
}
struct Node {
    key: Key,
    transition: Option<Edge>,
}
pub(super) struct Edge {
    pub end: Option<Reason>,
    pub costs: Vec<usize>,
    pub replacement: bool,
    roll: bool,
    choices: Vec<Choice>,
}
impl Edge {
    fn stop(end: Reason) -> Self {
        Self {
            end: Some(end),
            costs: vec![],
            replacement: false,
            roll: false,
            choices: vec![],
        }
    }
    pub fn draw(&self, seed: &mut u32, alternate: bool) -> usize {
        if !self.roll {
            return self.choices[0].target;
        }
        let column = usize::from(alternate);
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let total = self.choices.last().unwrap().sum[column];
        let k = (u64::from(*seed) * total) >> 32;
        self.choices[self.choices.partition_point(|v| v.sum[column] <= k)].target
    }
}
struct Choice {
    sum: [u64; 2],
    target: usize,
}
pub(super) struct Graph<'a> {
    request: &'a Request,
    proof: &'a Proof,
    settings: &'a Settings,
    template: Item,
    model: &'a Model,
    lookup: BTreeMap<&'static str, usize>,
    pool: Vec<Line>,
    nodes: Vec<Node>,
    index: HashMap<Key, usize>,
    pub materials: Vec<String>,
}
impl<'a> Graph<'a> {
    pub fn new(
        item: &Item,
        request: &'a Request,
        proof: &'a Proof,
        settings: &'a Settings,
        state: &State,
        model: &'a Model,
    ) -> Result<Self> {
        let mut template = item.clone();
        template.affixes.clear();
        let mut pool = vec![];
        let mut lookup = BTreeMap::new();
        for m in item.pool() {
            lookup.insert(m.id.as_str(), pool.len());
            let line = if let Some(l) = item.affixes.iter().find(|l| l.modifier.id == m.id) {
                l.clone()
            } else {
                Line::new(m, None)?
            };
            pool.push(line);
        }
        let mut first = Key {
            rarity: item.rarity,
            first: true,
            ..Default::default()
        };
        if state.phase == Phase::OpeningMiss {
            first = Key::failed();
        } else {
            first.mods = item
                .affixes
                .iter()
                .map(|l| {
                    lookup
                        .get(l.modifier.id.as_str())
                        .copied()
                        .context("An affix lies outside the ordinary pool.")
                })
                .collect::<Result<Vec<_>>>()?;
            first.mods.sort_unstable();
            first.miss = state
                .miss
                .as_deref()
                .map(|id| {
                    lookup
                        .get(id)
                        .copied()
                        .context("The pending miss lies outside the pool.")
                })
                .transpose()?;
        }
        let mut graph = Self {
            request,
            proof,
            settings,
            template,
            model,
            lookup,
            pool,
            nodes: vec![],
            index: HashMap::new(),
            materials: vec![],
        };
        graph.intern(first);
        Ok(graph)
    }
    fn intern(&mut self, key: Key) -> usize {
        if let Some(&v) = self.index.get(&key) {
            return v;
        }
        let i = self.nodes.len();
        self.index.insert(key.clone(), i);
        self.nodes.push(Node {
            key,
            transition: None,
        });
        i
    }
    pub fn expanded(&self) -> usize {
        self.nodes.iter().filter(|n| n.transition.is_some()).count()
    }
    pub fn load(&mut self, k: usize, cancel: &Cancel) -> Result<()> {
        if self.nodes[k].transition.is_none() {
            cancel.check()?;
            ensure!(
                self.nodes.len() <= 25_000,
                "Rehearsal exceeded the checked state limit. Restrict targets or reduce the path limit."
            );
            let transition = self.expand(self.nodes[k].key.clone())?;
            self.nodes[k].transition = Some(transition)
        }
        Ok(())
    }
    pub fn edge(&self, k: usize) -> &Edge {
        self.nodes[k].transition.as_ref().unwrap()
    }
    fn charge(&mut self, operation: &Operation) -> Vec<usize> {
        let mut ids = Vec::new();
        for (name, n) in operation.materials() {
            let index = self
                .materials
                .iter()
                .position(|v| v == &name)
                .unwrap_or_else(|| {
                    self.materials.push(name);
                    self.materials.len() - 1
                });
            ids.extend(std::iter::repeat_n(index, n as usize));
        }
        ids
    }
    fn fixed(&mut self, op: Operation, key: Key) -> Edge {
        let costs = self.charge(&op);
        Edge {
            end: None,
            costs,
            replacement: op == Operation::Restart,
            roll: false,
            choices: vec![Choice {
                sum: [1, 1],
                target: self.intern(key),
            }],
        }
    }
    fn expand(&mut self, key: Key) -> Result<Edge> {
        if key.failed_opening {
            return Ok(self.fixed(Operation::Restart, Key::default()));
        }
        let mut item = self.template.clone();
        item.rarity = key.rarity;
        item.affixes = key.mods.iter().map(|&i| self.pool[i].clone()).collect();
        let mut req = self.request.clone();
        req.strategy.final_slot = Finale::Exalt;
        req.strategy.reset_once();
        if !key.first {
            req.strategy.aim = Aim::Auto;
        }
        let mut state = State::default();
        if let Some(i) = key.miss {
            let bad = &self.pool[i].modifier;
            if self.pool[i].fractured || self.pool[i].marked {
                return Ok(Edge::stop(Reason::Selection));
            }
            state.miss = Some(bad.id.clone());
            req.goals.changes.insert(bad.id.clone(), Intent::Replace);
            match repair(
                item.rarity,
                item.affixes
                    .iter()
                    .filter(|l| !l.fractured)
                    .map(|l| &l.modifier),
                bad,
            ) {
                Repair::Combined(_) => return Ok(Edge::stop(Reason::Combined)),
                Repair::Tied | Repair::Blocked => return Ok(Edge::stop(Reason::Preview)),
                _ => (),
            }
        } else if req.goals.met(&item) || self.settings.five && item.affixes.len() >= 5 {
            return Ok(Edge::stop(Reason::Success));
        }
        if key.first && (self.request.strategy.fracture || self.request.strategy.lock) {
            return Ok(Edge::stop(Reason::Selection));
        }
        let Ok(op) = route::next(&item, &req, self.proof, &state, &[]) else {
            return Ok(Edge::stop(Reason::Blocked));
        };
        let mut held = key;
        held.first = false;
        if let Some(i) = held.miss.take() {
            held.mods.retain(|v| *v != i);
        }
        if matches!(op, Operation::Strip { .. }) {
            return Ok(self.fixed(op, held));
        }
        let Operation::Roll(roll) = &op else {
            return Ok(Edge::stop(Reason::Selection));
        };
        let mut rows = roll.pool(&item)?;
        if item.spec.class == "Two Hand Sword" {
            rows.sort_by_cached_key(|m| {
                (
                    ORDER
                        .iter()
                        .position(|name| *name == m.family)
                        .unwrap_or(usize::MAX),
                    m.tier,
                )
            });
        }
        held.rarity = roll.orb.resulting();
        let mut choices = Vec::with_capacity(rows.len());
        let mut sum = [0_u64; 2];
        for m in rows {
            let accepted = roll.accepts(&item, &req.goals, m);
            let next = if roll.orb == Orb::Transmutation && !accepted {
                Key::failed()
            } else {
                let mut next = held.clone();
                let &id = self
                    .lookup
                    .get(m.id.as_str())
                    .context("Missing pool identity")?;
                next.mods.push(id);
                next.mods.sort_unstable();
                if !accepted {
                    next.miss = Some(id);
                }
                next
            };
            let target = self.intern(next);
            for (i, cumulative) in sum.iter_mut().enumerate() {
                *cumulative += u64::from(self.model.weight(m, i == 1));
            }
            choices.push(Choice { target, sum });
        }
        ensure!(
            sum.iter().all(|v| *v > 0 && *v <= u32::MAX as u64),
            "Incomplete relative weights"
        );
        Ok(Edge {
            end: None,
            costs: self.charge(&op),
            replacement: false,
            roll: true,
            choices,
        })
    }
}
