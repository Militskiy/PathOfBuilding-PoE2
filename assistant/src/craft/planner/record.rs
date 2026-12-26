//! Validate an explicitly recorded outcome against the offered operation.
//! Only commit a new in-memory history after rechecking the entire transition.
use super::{
    Cancel, Intent, Item, Journal, Line, Method, Operation, Orb, Phase, Report, Request, State,
    library, read_item, recipe,
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::path::Path;

#[derive(Default, Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Observation {
    pub modifier: Option<String>,
    pub rolls: Option<Vec<f64>>,
    pub item: Option<String>,
    pub confirmed: bool,
    pub verified: bool,
    pub acknowledge_cost: bool,
    pub only_unwanted: Option<bool>,
}
fn same_item(a: &Item, b: &Item) -> bool {
    a.base == b.base
        && a.spec == b.spec
        && a.item_level == b.item_level
        && a.rarity == b.rarity
        && a.quality == b.quality
        && a.implicits == b.implicits
        && a.enchants == b.enchants
        && a.sockets == b.sockets
        && a.restrictions == b.restrictions
}
fn reconciled(expected: &Item, actual: &Item) -> bool {
    same_item(expected, actual)
        && expected.affixes.len() == actual.affixes.len()
        && expected.affixes.iter().all(|l| {
            actual.line(&l.modifier.family).is_some_and(|a| {
                l.modifier == a.modifier
                    && l.fractured == a.fractured
                    && l.marked == a.marked
                    && (l.rolls.is_none() || l.rolls == a.rolls)
            })
        })
}
fn new_line(candidate: &Item, incoming: Option<&Item>, event: &Observation) -> Result<Line> {
    if let Some(item) = incoming {
        let mut delta = item.affixes.iter().filter(|l| {
            !candidate
                .affixes
                .iter()
                .any(|old| old.modifier.id == l.modifier.id)
        });
        let next = delta
            .next()
            .context("Identify the single incoming modifier and its tier.")?;
        ensure!(
            delta.next().is_none(),
            "Multiple new modifiers. Stop and review the item."
        );
        Ok(next.clone())
    } else {
        let key = event
            .modifier
            .as_deref()
            .context("Select the modifier and tier you actually saw.")?;
        Line::new(
            library().modifier(&candidate.base, key)?,
            event.rolls.clone(),
        )
    }
}
fn remove(item: &mut Item, state: &mut State, request: &mut Request) -> Result<Line> {
    let id = state.miss.take().context("No removable miss recorded.")?;
    let old = item.remove(&id)?;
    ensure!(
        request.goals.intent(&old) != Intent::Keep,
        "Removing a keeper is forbidden."
    );
    request.goals.changes.remove(&id);
    Ok(old)
}
fn set_miss(state: &mut State, request: &mut Request, line: &Line) {
    state.miss = Some(line.modifier.id.clone());
    request
        .goals
        .changes
        .insert(line.modifier.id.clone(), Intent::Replace);
}
fn classify(
    request: &Request,
    before: &Item,
    after: &Item,
    line: &Line,
    opening: bool,
) -> Result<bool> {
    let m = &line.modifier;
    let desired = &request.goals;
    if opening
        && m.side == super::Side::Suffix
        && desired.hard().any(|g| {
            !g.total
                && g.definition(before)
                    .is_ok_and(|v| v.side == super::Side::Prefix)
        })
    {
        return Ok(false);
    }
    let explicit = desired
        .hard()
        .filter(|g| !g.total && super::alias(&g.family) == m.family)
        .collect::<Vec<_>>();
    if !explicit.is_empty() {
        if explicit.iter().all(|g| g.matches_line(line)) {
            return Ok(true);
        }
        if line.rolls.is_none() && explicit.iter().all(|g| g.possible(m)) {
            bail!("Enter the observed numeric values. The tier alone cannot resolve this target.")
        }
        return Ok(false);
    }
    for g in desired.hard().filter(|g| g.total && !g.met(before)) {
        if g.contributors(after).iter().any(|(id, _)| *id == m.id) {
            ensure!(
                line.rolls.is_some(),
                "Enter the actual numeric value of the contributor."
            );
            if g.exact && g.value(after).zip(g.roll).is_some_and(|(v, n)| v.low > n) {
                return Ok(false);
            }
            return Ok(true);
        }
    }
    Ok(false)
}
impl Journal {
    pub fn record(&self, report: &Report, input: &Observation) -> Result<(Item, Request, Self)> {
        let step = report
            .progress
            .next
            .as_ref()
            .context("No verified next operation. Review the current item.")?;
        let origin = &report.item;
        ensure!(
            input.confirmed,
            "Confirm what you actually used and observed. Nothing was recorded."
        );
        if let Some(stop) = &step.blocked {
            bail!("{stop}")
        }
        ensure!(
            !step.confirmation || input.verified,
            "Verify that only the unwanted modifier is highlighted in game."
        );
        ensure!(
            !step.needs_price_ack || input.acknowledge_cost,
            "Confirm unknown or stale costs separately."
        );
        ensure!(
            report.rules == super::RULES
                && report.warnings.is_empty()
                && report.conflicts.is_empty(),
            "Recheck data before recording."
        );
        ensure!(
            step.op.accepts_modifier() || input.modifier.is_none() && input.rolls.is_none(),
            "Unexpected modifier input for this step"
        );
        ensure!(
            input.only_unwanted.is_none() || matches!(step.op, Operation::Inspect),
            "Unexpected preview selection"
        );
        let incoming = input.item.as_deref().map(read_item).transpose()?;
        if let Some(paste) = &incoming {
            paste.check_ready()?;
            ensure!(
                input.modifier.is_none() && input.rolls.is_none(),
                "Use either the pasted item or the selected result"
            );
        }
        let mut item = origin.clone();
        let mut state = self.review_state(origin, &report.request, &report.proof)?;
        ensure!(
            state == report.progress.state,
            "The pending recovery selection changed. Recheck the item."
        );
        let mut request = report.request.clone();
        let mut result = step.title.clone();
        match &step.op {
            Operation::Forced { material, method } => {
                let rule = recipe::legal(origin, &request.goals, material)?;
                if *method == Method::Upgrade {
                    let line = new_line(origin, incoming.as_ref(), input)?;
                    ensure!(
                        !line.fractured && !line.marked,
                        "The added modifier has an unverified state."
                    );
                    let roll =
                        recipe::upgrade_roll(material).context("Unsupported upgrade currency")?;
                    let allowed = roll.pool(origin)?;
                    ensure!(
                        allowed.iter().any(|m| **m == line.modifier)
                            && report.proof.selected.as_ref().is_some_and(|p| p
                                .proof
                                .root
                                .outcomes
                                .contains_key(&line.modifier.label())),
                        "This modifier was not covered by the upgrade proof."
                    );
                    item = roll.prepared(origin)?;
                    result = line.effect();
                    item.insert(line)?;
                } else {
                    item = rule.outcome(origin)?;
                }
                if *method == Method::Promote {
                    let mut line = new_line(origin, incoming.as_ref(), input)?;
                    let expected = item.affixes.last_mut().unwrap();
                    ensure!(
                        line.modifier == expected.modifier && !line.fractured && !line.marked,
                        "The observed modifier differs from the guaranteed addition. Stop and check."
                    );
                    let cover = recipe::successors(origin, &request.goals, &rule)?;
                    ensure!(
                        cover.len() == 1
                            || cover.iter().any(|(_, b)| b.affixes.last() == Some(&line)),
                        "Choose the actual roll used to select the next branch."
                    );
                    result = line.effect();
                    std::mem::swap(&mut line, expected);
                }
            }
            Operation::Roll(r) => {
                item = r.prepared(origin)?;
                if let Some(id) = &r.remove {
                    ensure!(state.miss.as_ref() == Some(id), "Wrong removal target");
                    state.miss = None;
                    request.goals.changes.remove(id);
                }
                let line = new_line(&item, incoming.as_ref(), input)?;
                ensure!(
                    step.choices.iter().any(|m| **m == line.modifier)
                        && !line.fractured
                        && !line.marked,
                    "The observed tier or side is outside this operation's pool. Stop and recheck."
                );
                let mut held = item.clone();
                held.rarity = origin.rarity;
                item.insert(line.clone())?;
                let opening = r.orb == Orb::Transmutation;
                let accepted = classify(&request, &held, &item, &line, opening)?;
                if !accepted {
                    set_miss(&mut state, &mut request, &line);
                    if opening {
                        state.phase = Phase::OpeningMiss
                    }
                }
                result = format!(
                    "{} · {} · {}",
                    if accepted { "Accepted" } else { "Miss" },
                    line.modifier.label(),
                    line.effect().replace('\n', " & ")
                );
                if let Some(id) = &r.remove {
                    let removed = library().modifier(&origin.base, id)?;
                    result = format!("Removed {} · {result}", removed.label());
                }
            }
            Operation::Restart => {
                ensure!(
                    state.phase == Phase::OpeningMiss && item.affixes.len() == 1,
                    "A later miss cannot restart the base"
                );
                ensure!(
                    input.verified,
                    "Confirm an independent, matching fresh base. The missed item stays separate."
                );
                remove(&mut item, &mut state, &mut request)?;
                item.rarity = super::Rarity::Normal;
                state.phase = Phase::Work;
                state.replacements += 1;
                result = format!(
                    "Replacement base {} · prior item set aside",
                    state.replacements
                );
            }
            Operation::Strip { .. } | Operation::AnnulPreview | Operation::Light => {
                let old = remove(&mut item, &mut state, &mut request)?;
                ensure!(
                    old.marked == matches!(step.op, Operation::Light),
                    "The recorded mark is missing or ambiguous."
                );
                state.phase = Phase::Work;
                result = format!("Removed {}", old.modifier.label());
            }
            Operation::Fracture => {
                ensure!(
                    input.verified,
                    "Confirm every present value was acceptable and record only the actual fracture."
                );
                let id = if let Some(new) = &incoming {
                    new.affixes
                        .iter()
                        .find(|l| l.fractured)
                        .map(|l| l.modifier.id.as_str())
                } else {
                    input.modifier.as_deref()
                }
                .context("Identify the actual fractured line.")?;
                ensure!(
                    input.rolls.is_none() && step.choices.iter().any(|m| m.id == id),
                    "Invalid fracture observation."
                );
                let line = item
                    .affixes
                    .iter_mut()
                    .find(|l| l.modifier.id == id)
                    .context("This modifier is absent.")?;
                line.fractured = true;
                result = format!("Fractured {}", line.modifier.label());
            }
            Operation::Lock => state.phase = Phase::Inspect,
            Operation::Inspect => {
                state.phase = if input
                    .only_unwanted
                    .context("Record the observed preview.")?
                {
                    Phase::GoodPreview
                } else {
                    Phase::BadPreview
                };
                result = if state.phase == Phase::GoodPreview {
                    "Preview removes exactly the unwanted line."
                } else {
                    "Bad or ambiguous preview. Annulment was not applied."
                }
                .into();
            }
            Operation::Divine => {
                ensure!(
                    input.verified,
                    "Confirm that all unlocked values could change and the preview was cleared."
                );
                let new = incoming
                    .as_ref()
                    .context("Paste the item after rerolling values.")?;
                ensure!(
                    same_item(origin, new)
                        && origin.affixes.len() == new.affixes.len()
                        && origin
                            .affixes
                            .iter()
                            .all(|l| new.line(&l.modifier.family).is_some_and(|a| a.modifier
                                == l.modifier
                                && a.rolls.is_some()
                                && l.fractured == a.fractured
                                && l.marked == a.marked
                                && (!l.fractured || a.same_roll(l)))),
                    "Value reroll changed a tier, fracture or protected property. Stop."
                );
                item = new.clone();
                state.phase = Phase::Work;
                result = "Rechecked every tier after reroll. The previous Lock no longer applies."
                    .into();
            }
            Operation::Bone { .. } => {
                ensure!(
                    input.verified && incoming.is_none(),
                    "Confirm the pending desecration in game. Record the chosen line at the Well."
                );
                state.phase = Phase::Reveal;
            }
            Operation::Echo => {
                ensure!(
                    state.phase == Phase::Reveal && input.verified && incoming.is_none(),
                    "Only a single confirmed offer reroll is allowed."
                );
                state.phase = Phase::SecondReveal;
            }
            Operation::Well => {
                ensure!(
                    input.verified,
                    "Confirm the unique desecrated mark on the observed line."
                );
                let mut line = new_line(origin, incoming.as_ref(), input)?;
                ensure!(
                    step.choices.iter().any(|m| **m == line.modifier)
                        && !line.fractured
                        && (incoming.is_none() || line.marked),
                    "Unknown or unmarked outcome. Do not remove anything."
                );
                line.marked = true;
                item.insert(line.clone())?;
                let accepted = classify(&request, origin, &item, &line, false)?;
                if !accepted {
                    set_miss(&mut state, &mut request, &line);
                }
                state.phase = Phase::Work;
                result = format!(
                    "{} · marked {}",
                    if accepted { "Accepted" } else { "Miss" },
                    line.modifier.label()
                );
            }
        }
        if let Some(paste) = incoming {
            ensure!(
                reconciled(&item, &paste),
                "The pasted item differs from the predicted successor. Stop and verify the base, keepers, values, sockets and mark. No step was recorded."
            );
            item = paste;
        }
        request.strategy.reset_once();
        request.exalt = Default::default();
        request.rehearsal = None;
        item.check_ready()?;
        request.goals.validate(&item)?;
        let mut next = self.clone();
        next.receipt(report, &item, state, result)?;
        Ok((item, request, next))
    }
}
/// Revalidate the chosen step with the worker's current league snapshot before
/// accepting an observation. A price change requires a fresh confirmation.
pub fn advance(
    home: &Path,
    report: &Report,
    journal: &Journal,
    event: &Observation,
    cancel: &Cancel,
) -> Result<(Report, Journal)> {
    // A rehearsal is a one-off query. Never resample when validating an observation.
    let mut prior = report.request.clone();
    prior.rehearsal = None;
    let fresh = super::analyze_in(home, &report.league, &report.item, &prior, cancel, journal)?;
    let same = fresh
        .progress
        .next
        .as_ref()
        .zip(report.progress.next.as_ref())
        .is_some_and(|(a, b)| a.op == b.op && a.bill == b.bill && a.blocked == b.blocked);
    ensure!(
        same,
        "The plan or its prices changed. Recheck before recording an expense."
    );
    let (item, request, next) = journal.record(&fresh, event)?;
    let revised = super::analyze_in(home, &report.league, &item, &request, cancel, &next)?;
    Ok((revised, next))
}
