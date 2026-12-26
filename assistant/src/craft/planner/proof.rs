//! Bounded AND/OR proof search and a second pass over every branch.
//! We never sample outcomes here. The roll partition is a complete cover.
//! The reviewed actions cannot remove or change a prior line or occupied socket.
use super::{
    Bill, Book, Cancel, Counts, ESSENCE_REVISION, Goals, Interval, Item, Method, REVISION, RULES,
    Recipe, Request, combined, ingredients, one, recipe,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const BOUND: u8 = 5;
const MAX_STATES: usize = 4096;
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub enum Status {
    Satisfied,
    Guaranteed,
    Conflicting,
    NoProof,
    Incomplete,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Satisfied => "Already satisfied",
            Self::Guaranteed => "Guaranteed in the reviewed scope",
            Self::Conflicting => "Conflicting requirements",
            Self::NoProof => "No guarantee found",
            Self::Incomplete => "Incomplete check",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub before: String,
    pub operation: Option<String>,
    /// Keys are observations visible on the item, never a hidden roll ID.
    pub outcomes: BTreeMap<String, Decision>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    pub identity: String,
    pub root: Decision,
}
fn identity(item: &Item, request: &Request) -> String {
    crate::item::hash(
        &serde_json::to_string(&(
            RULES,
            REVISION,
            ESSENCE_REVISION,
            super::CATALOG_REVISION,
            item.fingerprint(),
            &request.goals,
            &request.resources.excluded,
        ))
        .unwrap(),
    )
}
#[derive(Clone, Debug, Serialize)]
pub struct Instruction {
    pub rule: Recipe,
    pub price: Bill,
    pub cumulative: super::Money,
}
#[derive(Clone, Debug, Serialize)]
pub struct Leaf {
    pub finished_item: Item,
    pub instructions: Vec<Instruction>,
    pub observed: Vec<String>,
    pub operations: Vec<String>,
    pub amounts: Counts,
    pub stats: Vec<Option<Interval>>,
    pub preferred: usize,
    pub cost: Bill,
}
#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub proof: Certificate,
    pub paths: Vec<Leaf>,
    pub steps: usize,
    pub worst: Bill,
    pub best: Bill,
}
#[derive(Clone, Debug, Serialize)]
pub struct Alternative {
    pub first: String,
    pub steps: usize,
    pub worst: Bill,
}
#[derive(Clone, Debug, Serialize)]
pub struct Proof {
    pub status: Status,
    pub bound: u8,
    pub visited: usize,
    pub considered: usize,
    pub complete: bool,
    pub scope: String,
    pub selected: Option<Plan>,
    pub alternatives: Vec<Alternative>,
    pub witness: Vec<String>,
    pub cheapest: bool,
}
impl Proof {
    pub fn note(&self) -> String {
        match self.status{
            Status::Satisfied=>"All required predicates already hold. No additional spend.".into(),
            Status::Guaranteed=>{
                let plan=self.selected.as_ref().unwrap();
                let mut s = if plan.steps == 1 {
                    "Every reviewed result reaches the required targets in one operation on this item.".into()
                } else {
                    format!("Every reviewed result reaches the required targets in at most {} operations on this item.", plan.steps)
                };
                if self.cheapest{s.push_str(" Lowest worst-case consumption among fully priced routes that fit the current limits.")}
                if !self.complete{s.push_str(" Other routes could not be fully checked.")}
                if !plan.worst.status.usable(){s.push_str(" Outcome verified. Hold spending pending price, stock or budget review.")}
                s
            }
            Status::Conflicting=>"Resolve the listed conflicts before planning a spend.".into(),
            Status::NoProof=>"No safe path in this scope. Review the worst roll, try a lower target or explicitly opt into risky planning.".into(),
            Status::Incomplete=>"An input or rule needs review. No conclusion about impossibility.".into(),
        }
    }
}

fn preserved(start: &Item, x: &Item) -> bool {
    start.spec == x.spec
        && start.base == x.base
        && start.item_level == x.item_level
        && start.quality == x.quality
        && start.implicits == x.implicits
        && start.enchants == x.enchants
        && start.affixes.iter().all(|l| x.affixes.contains(l))
        && start.sockets.len() <= x.sockets.len()
        && start
            .sockets
            .iter()
            .enumerate()
            .all(|(i, s)| s == "empty" || x.sockets[i] == *s)
}
/// Read a certificate against the current item, goals, rules and prices. Rebuild
/// preconditions and branch labels independently of the search and its cache.
pub fn replay(
    item: &Item,
    request: &Request,
    proof: &Certificate,
    book: &Book,
    cancel: &Cancel,
) -> Result<Vec<Leaf>> {
    item.check_ready()?;
    request.goals.validate(item)?;
    ensure!(
        request.resources == book.resources && identity(item, request) == proof.identity,
        "The item, choices or rules changed. Recompute the plan."
    );
    let mut walk = Verifier {
        start: item,
        request,
        book,
        cancel,
        paths: vec![],
        observed: vec![],
        instructions: vec![],
        operations: vec![],
    };
    walk.visit(item, &proof.root, &Counts::new())?;
    ensure!(!walk.paths.is_empty(), "Proof has no successful leaves");
    Ok(walk.paths)
}
struct Verifier<'a> {
    start: &'a Item,
    request: &'a Request,
    book: &'a Book,
    cancel: &'a Cancel,
    paths: Vec<Leaf>,
    observed: Vec<String>,
    instructions: Vec<Instruction>,
    operations: Vec<String>,
}
impl Verifier<'_> {
    fn visit(&mut self, item: &Item, decision: &Decision, counts: &Counts) -> Result<()> {
        self.cancel.check()?;
        ensure!(
            decision.before == item.fingerprint() && preserved(self.start, item),
            "Proof changed the item or a protected value"
        );
        let goals = &self.request.goals;
        let Some(name) = &decision.operation else {
            ensure!(
                decision.outcomes.is_empty() && goals.met(item),
                "Unproved terminal outcome"
            );
            self.paths.push(Leaf {
                finished_item: item.clone(),
                observed: self.observed.clone(),
                instructions: self.instructions.clone(),
                operations: self.operations.clone(),
                amounts: counts.clone(),
                stats: goals.targets.iter().map(|g| g.value(item)).collect(),
                preferred: preferences(item, goals),
                cost: self.book.price(counts),
            });
            return Ok(());
        };
        ensure!(
            self.operations.len() < usize::from(BOUND),
            "Proof exceeds the operation limit"
        );
        ensure!(
            !self.request.resources.excluded.contains(name),
            "Excluded material"
        );
        let rule = recipe::legal(item, goals, name)?;
        let branches = recipe::successors(item, goals, &rule)?;
        ensure!(
            !branches.is_empty() && branches.len() == decision.outcomes.len(),
            "Missing or extra outcome"
        );
        let mut labels = BTreeSet::new();
        let used = combined(counts, &one(name));
        self.instructions.push(Instruction {
            rule: rule.clone(),
            price: self.book.price(&one(name)),
            cumulative: self.book.price(&used).consumed,
        });
        self.operations.push(name.to_string());
        for (observation, next) in branches {
            ensure!(
                labels.insert(observation.clone()) && next != *item,
                "Unobservable choice or cycle"
            );
            let decision = decision
                .outcomes
                .get(&observation)
                .context("No continuation for this observation")?;
            self.observed.push(observation);
            self.visit(&next, decision, &used)?;
            self.observed.pop();
        }
        self.operations.pop();
        self.instructions.pop();
        Ok(())
    }
}
fn preferences(item: &Item, g: &Goals) -> usize {
    g.targets
        .iter()
        .filter(|v| v.preferred && v.met(item))
        .count()
}
#[derive(Clone)]
struct Candidate {
    root: Decision,
    worst: Bill,
    steps: usize,
    optional: usize,
}
fn cost_key(bill: &Bill) -> (u8, u64) {
    // Positive finite floats have the same ordering as their bit patterns.
    let live = bill.consumed.ex.is_some() && !bill.stale;
    let rank = match (bill.status.usable(), live) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
    };
    (rank, bill.consumed.ex.unwrap_or(f64::INFINITY).to_bits())
}
impl Candidate {
    fn key(&self) -> ((u8, u64), usize, std::cmp::Reverse<usize>) {
        (
            cost_key(&self.worst),
            self.steps,
            std::cmp::Reverse(self.optional),
        )
    }
}
type MemoKey = (String, Counts, u8);
struct Search<'a> {
    req: &'a Request,
    book: &'a Book,
    cancel: &'a Cancel,
    names: Vec<(Method, String)>,
    cache: BTreeMap<MemoKey, Option<Candidate>>,
    out: Proof,
}
impl Search<'_> {
    fn witness(&mut self, text: String) {
        if self.out.witness.len() < 12 && !self.out.witness.contains(&text) {
            self.out.witness.push(text)
        }
    }
    fn walk(&mut self, item: &Item, used: &Counts, left: u8) -> Result<Option<Candidate>> {
        self.cancel.check()?;
        let goals = &self.req.goals;
        let before = item.fingerprint();
        let key = (before.clone(), used.clone(), left);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit.clone());
        }
        if self.out.visited >= MAX_STATES {
            self.out.complete = false;
            self.witness("State limit reached. The comparison is incomplete.".into());
            return Ok(None);
        }
        self.out.visited += 1;
        if goals.met(item) {
            return Ok(Some(Candidate {
                root: Decision {
                    before,
                    operation: None,
                    outcomes: Default::default(),
                },
                worst: self.book.price(used),
                steps: 0,
                optional: preferences(item, goals),
            }));
        }
        if left == 0 {
            return Ok(None);
        }
        let mut best = None::<Candidate>;
        for index in 0..self.names.len() {
            let (kind, name) = self.names[index].clone();
            // Essences and socket operations commute, but the Essence roll
            // can inform the insert choice. Test the promotion first.
            if matches!(kind, Method::Promote | Method::Upgrade) && !used.is_empty() {
                continue;
            }
            if kind == Method::Socket && item.sockets.iter().any(|s| s == "empty") {
                continue;
            }
            let Ok(rule) = recipe::legal(item, goals, &name) else {
                continue;
            };
            if kind != Method::Promote && !recipe::relevant(item, goals, &rule) {
                continue;
            }
            self.out.considered += 1;
            let Some(candidate) = self.try_rule(item, &rule, used, left)? else {
                continue;
            };
            if left == BOUND {
                self.out.alternatives.push(Alternative {
                    first: name,
                    steps: candidate.steps,
                    worst: candidate.worst.clone(),
                });
            }
            if best.as_ref().is_none_or(|old| candidate.key() < old.key()) {
                best = Some(candidate)
            }
        }
        self.cache.insert(key, best.clone());
        Ok(best)
    }
    fn try_rule(
        &mut self,
        item: &Item,
        rule: &Recipe,
        used: &Counts,
        left: u8,
    ) -> Result<Option<Candidate>> {
        let goals = &self.req.goals;
        let outcomes = match recipe::successors(item, goals, rule) {
            Ok(v) if !v.is_empty() => v,
            Err(e) => {
                self.out.complete = false;
                self.witness(format!("{} · {e}", rule.material));
                return Ok(None);
            }
            _ => {
                self.out.complete = false;
                return Ok(None);
            }
        };
        let mut decision = Decision {
            before: item.fingerprint(),
            operation: Some(rule.material.clone()),
            outcomes: Default::default(),
        };
        let mut worst: Option<Bill> = None;
        let mut steps = 0;
        let mut optional = usize::MAX;
        let counts = combined(used, &one(&rule.material));
        for (label, next) in outcomes {
            if next == *item || !preserved(item, &next) || decision.outcomes.contains_key(&label) {
                self.out.complete = false;
                self.witness(format!(
                    "{} · destructive, repeated or indistinguishable state",
                    rule.material
                ));
                return Ok(None);
            }
            let Some(child) = self.walk(&next, &counts, left - 1)? else {
                if left == BOUND {
                    let unmet = goals
                        .hard()
                        .filter(|g| !g.met(&next))
                        .map(|g| g.label(&next))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let example = if let Some(id) = &rule.modifier
                        && let Some(l) = next.affixes.iter().find(|l| l.modifier.id == *id)
                    {
                        let mut rolls = super::ranges(&l.modifier.effect)
                            .iter()
                            .map(|r| r.low)
                            .collect::<Vec<_>>();
                        if let Some(values) = &l.rolls {
                            rolls.clone_from(values)
                        }
                        if let Some(g) = goals.hard().find(|g| {
                            !g.total
                                && g.exact
                                && super::alias(&g.family) == l.modifier.family
                                && !g.met(&next)
                        }) && rolls.get(g.component).copied() == g.roll
                            && l.rolls.is_none()
                        {
                            rolls[g.component] =
                                super::ranges(&l.modifier.effect)[g.component].high;
                        }
                        super::render(&l.modifier.effect, &rolls).unwrap_or(label)
                    } else {
                        label
                    };
                    self.witness(format!(
                        "{} · {example}. No proven continuation{}.",
                        rule.material,
                        if unmet.is_empty() {
                            String::new()
                        } else {
                            format!(" for {unmet}")
                        }
                    ));
                }
                return Ok(None);
            };
            steps = steps.max(child.steps + 1);
            optional = optional.min(child.optional);
            if worst
                .as_ref()
                .is_none_or(|w| cost_key(w) < cost_key(&child.worst))
            {
                worst = Some(child.worst)
            }
            decision.outcomes.insert(label, child.root);
        }
        Ok(Some(Candidate {
            root: decision,
            worst: worst.context("Missing branch cost")?,
            steps,
            optional,
        }))
    }
}
pub(super) fn prove(
    item: &Item,
    req: &Request,
    book: &Book,
    warnings: &[String],
    conflicts: &[String],
    cancel: &Cancel,
) -> Result<Proof> {
    let out=Proof{status:Status::NoProof,bound:BOUND,visited:0,considered:0,complete:true,selected:None,alternatives:vec![],witness:vec![],cheapest:false,
    scope:"Original item only. Standard Magic-to-Rare Essences with a single mapped ordinary modifier, ordinary armour sockets and reviewed fixed inserts. A single requested Normal-to-Magic or Magic-to-Rare upgrade can also use Transmutation or Regal when all stat goals already hold and every tier passes replay. No replacements, removals, pending Omens, retries or special crafts. Assumes an unchanged patch and no active effects.".into()};
    if !warnings.is_empty() {
        return Ok(Proof {
            status: Status::Incomplete,
            complete: false,
            ..out
        });
    }
    if !conflicts.is_empty() {
        return Ok(Proof {
            status: Status::Conflicting,
            ..out
        });
    }
    let mut names = vec![];
    if !req.goals.met(item) {
        for recipe in ingredients(item, &req.goals) {
            if req.resources.excluded.contains(&recipe.material) {
                continue;
            }
            if (recipe.applies() || recipe.method == Method::Insert)
                && recipe::relevant(item, &req.goals, &recipe)
            {
                names.push((recipe.method, recipe.material));
            }
        }
        // A second socket may only be available after an insert, or vice versa.
        if req.goals.allow_sockets
            && names.iter().any(|(m, _)| *m == Method::Insert)
            && !names.iter().any(|(m, _)| *m == Method::Socket)
            && !req.resources.excluded.contains(super::ARTIFICER)
        {
            names.push((Method::Socket, super::ARTIFICER.into()))
        }
    }
    // For an otherwise exact tie (including missing prices), show the
    // ordinary grade before an upgrade with a higher level floor.
    names.sort_by_key(|(method, name)| {
        (
            *method,
            name.starts_with("Greater ") || name.starts_with("Perfect "),
            name.clone(),
        )
    });
    let mut search = Search {
        req,
        book,
        cancel,
        names,
        cache: Default::default(),
        out,
    };
    let best = search.walk(item, &Counts::new(), BOUND)?;
    let mut out = search.out;
    if let Some(result) = best {
        let proof = Certificate {
            identity: identity(item, req),
            root: result.root,
        };
        let paths = replay(item, req, &proof, book, cancel)?;
        let worst = paths
            .iter()
            .max_by_key(|p| cost_key(&p.cost))
            .context("No successful path")?
            .cost
            .clone();
        let best = paths
            .iter()
            .min_by_key(|p| cost_key(&p.cost))
            .unwrap()
            .cost
            .clone();
        ensure!(
            worst == result.worst || cost_key(&worst) == cost_key(&result.worst),
            "Consumption changed in proof replay"
        );
        out.status = if result.steps == 0 {
            Status::Satisfied
        } else {
            Status::Guaranteed
        };
        out.cheapest = result.steps != 0 && out.complete && cost_key(&worst).0 == 0;
        out.alternatives
            .retain(|p| Some(&p.first) != proof.root.operation.as_ref());
        out.alternatives.sort_by_key(|p| cost_key(&p.worst));
        out.selected = Some(Plan {
            proof,
            paths,
            steps: result.steps,
            worst,
            best,
        });
    } else if !out.complete {
        out.status = Status::Incomplete
    }
    Ok(out)
}
