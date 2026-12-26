//! Finite rehearsal. This module has no method to apply a result to an item,
//! player data, shopping list or progress journal.
mod funding;
mod graph;
mod stats;
#[cfg(test)]
mod tests;
use super::{Book, Cancel, Item, Phase, Proof, Request, State, Status, weights::Model};
use anyhow::{Context, Result, ensure};
use funding::{Basket, Term};
use graph::Graph;
use serde::{Deserialize, Serialize};
use stats::Collector;
pub use stats::{Distribution, MaterialUse, Results};
pub const TRIALS: usize = 10_000;
pub const POLICY: &str = concat!(
    "Use the selected grade throughout, the chosen side on the first action and automatic sides thereafter. ",
    "Use the selected Exalted Orb grade for the last slot. Pause before a Lock, combined removal or unknown selection. ",
    "Count replacements separately. Spending includes every path through its stop."
);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub seed: u32,
    pub limit: u16,
    pub five: bool,
    pub both: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            seed: 127843,
            limit: 250,
            five: false,
            both: true,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Reason {
    Success,
    Limit,
    Cap,
    Stock,
    Excluded,
    Quote,
    Combined,
    Preview,
    Selection,
    Blocked,
}
impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Success => "Target reached",
            Self::Limit => "Action limit",
            Self::Cap => "Shopping cap",
            Self::Stock => "Unreserved stock exhausted",
            Self::Excluded => "Material excluded",
            Self::Quote => "Missing or stale quote under cap",
            Self::Combined => "Whittling with Erasure needs confirmation",
            Self::Preview => "Unsafe or tied removal · preview required",
            Self::Selection => "Unmodelled selection or pending action",
            Self::Blocked => "No eligible next step",
        }
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Rehearsal {
    pub settings: Settings,
    pub evidence: super::WeightEvidence,
    pub policy: &'static str,
    pub states: usize,
    pub primary: Results,
    pub alternate: Option<Results>,
}
fn run(
    graph: &mut Graph,
    settings: Settings,
    book: &Book,
    alternate: bool,
    cancel: &Cancel,
) -> Result<Results> {
    let mut totals = Collector::default();
    let mut seed = settings.seed;
    let mut terms = Vec::new();
    let mut basket = Basket::new(book);
    for path in 0..TRIALS {
        if path % 16 == 0 {
            cancel.check()?
        }
        let mut node = 0;
        let mut paid = 0;
        let mut set_aside = false;
        basket.reset();
        let why = loop {
            graph.load(node, cancel)?;
            let edge = graph.edge(node);
            if let Some(reason) = edge.end {
                break reason;
            }
            set_aside |= edge.replacement;
            if paid >= settings.limit {
                break Reason::Limit;
            }
            while terms.len() < graph.materials.len() {
                terms.push(Term::from(book, &graph.materials[terms.len()]));
            }
            if let Err(why) = basket.pay(&edge.costs, &terms) {
                break why;
            }
            if !edge.replacement {
                paid += 1;
            }
            node = edge.draw(&mut seed, alternate);
        };
        totals.complete(why, &basket, &terms, paid, set_aside);
    }
    cancel.check()?;
    Ok(totals.finish(&graph.materials, book))
}
pub(super) fn rehearse(
    item: &Item,
    req: &Request,
    proof: &Proof,
    state: &State,
    book: &Book,
    settings: Settings,
    cancel: &Cancel,
) -> Result<Rehearsal> {
    cancel.check()?;
    item.check_ready()?;
    ensure!(
        (1..=250).contains(&settings.limit),
        "Choose 1 to 250 currency actions."
    );
    ensure!(
        req.strategy.risk,
        "Opt into risky planning before running a rehearsal."
    );
    ensure!(
        proof.status == Status::NoProof,
        "Resolve input conflicts or follow the proven route first."
    );
    ensure!(
        req.strategy
            .replace
            .as_ref()
            .is_none_or(|id| state.miss.as_ref() == Some(id)),
        "Resolve the selection of an existing modifier first."
    );
    ensure!(
        matches!(state.phase, Phase::Work | Phase::OpeningMiss) && !item.marked(),
        "Finish the pending reveal or preview before rehearsing."
    );
    ensure!(
        req.goals.hard().next().is_some() && req.goals.hard().all(|g| !g.total && g.roll.is_none()),
        "Rehearsal uses explicit family or tier targets. No complete within-tier numeric distribution is available."
    );
    ensure!(
        !settings.five
            || (req
                .goals
                .hard()
                .map(|g| super::alias(&g.family))
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == 6
                && item
                    .affixes
                    .iter()
                    .all(|l| req.goals.hard().any(|g| g.matches_line(l))
                        || state.miss.as_ref() == Some(&l.modifier.id))),
        "The five-keeper checkpoint requires six distinct target groups and no unrelated saved affix."
    );
    if let Some(id) = &state.miss {
        let line = item
            .affixes
            .iter()
            .find(|l| l.modifier.id == *id)
            .context("The recorded miss is missing. Recheck the item.")?;
        ensure!(
            req.goals.intent(line) == super::Intent::Replace,
            "The pending miss is protected. Review its lock first."
        );
    }
    let model = Model::for_item(item)
        .context("No complete weight profile. Rehearsal would require invented probabilities.")?;
    let mut graph = Graph::new(item, req, proof, &settings, state, model)?;
    let primary = run(&mut graph, settings, book, false, cancel)?;
    let alternate = if settings.both && model.has_alternate() {
        Some(run(&mut graph, settings, book, true, cancel)?)
    } else {
        None
    };
    Ok(Rehearsal {
        settings,
        policy: POLICY,
        evidence: model.info(),
        states: graph.expanded(),
        primary,
        alternate,
    })
}
