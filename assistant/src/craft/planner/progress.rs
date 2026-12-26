//! Player-entered history. This API has no path from the rehearsal sampler.
use super::{
    Bill, Book, Cancel, Counts, Funding, Item, Line, Method, Modifier, Money, Operation, Orb,
    Phase, Proof, Report, Request, State, Status, combined, recipe, route,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Receipt {
    pub number: usize,
    pub title: String,
    pub result: String,
    pub before: String,
    pub after: String,
    pub bill: Bill,
    pub materials: Counts,
    pub recorded_at: i64,
}
#[derive(Clone, Debug)]
struct Prior {
    item: Item,
    goals: super::Goals,
    state: State,
    strategy: super::Strategy,
}
#[derive(Clone, Debug, Default)]
pub struct Journal {
    pub(super) state: State,
    prior: Vec<Prior>,
    entries: Vec<Receipt>,
    league: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Progress {
    pub state: State,
    pub next: Option<Step>,
    pub stop: Option<String>,
    pub list: Vec<String>,
    pub receipts: Vec<Receipt>,
    pub used: Counts,
    pub consumed: Money,
    pub purchased: Money,
    pub can_aim: bool,
    pub can_fracture: bool,
    pub can_desecrate: bool,
    pub remaining: super::Resources,
}
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub op: Operation,
    pub title: String,
    pub quantities: Counts,
    pub bill: Bill,
    pub instruction: String,
    pub check: String,
    pub miss: String,
    pub choices: Vec<&'static Modifier>,
    pub confirmation: bool,
    pub needs_price_ack: bool,
    pub blocked: Option<String>,
}
/// A label in the target editor is not consent to remove anything.
/// Only the separately selected unlocked line can enter a recovery branch.
pub fn replaceable(item: &Item, goals: &super::Goals, line: &Line) -> bool {
    (item.rarity == super::Rarity::Rare
        || item.rarity == super::Rarity::Magic && item.affixes.len() >= 2)
        && !line.fractured
        && goals.intent(line) != super::Intent::Keep
        && !goals.hard().any(|g| !g.total && g.matches_line(line))
}
impl Journal {
    pub(super) fn review_state(&self, item: &Item, req: &Request, proof: &Proof) -> Result<State> {
        let mut state = self.state.clone();
        if req.strategy.risk
            && proof.status == Status::NoProof
            && let Some(id) = &req.strategy.replace
        {
            ensure!(
                state.phase == Phase::Work && state.miss.is_none(),
                "Resolve the current observation before selecting a starting modifier."
            );
            ensure!(
                item.affixes.iter().any(|line| line.modifier.id == *id
                    && replaceable(item, &req.goals, line)
                    && self.prior.first().is_none_or(|start| start
                        .item
                        .affixes
                        .iter()
                        .any(|original| original.modifier.id == line.modifier.id
                            && (original.rolls.is_none() || original.same_roll(line))))),
                "Choose one unwanted starting modifier marked May replace or Improve. Keepers, fractures and required matches are protected."
            );
            state.miss = Some(id.clone());
        }
        Ok(state)
    }
    pub fn undo(&mut self, req: &mut Request) -> Result<Item> {
        let prev = self.prior.pop().context("No recorded step to undo")?;
        self.entries.pop();
        self.state = prev.state;
        req.goals = prev.goals;
        req.strategy = prev.strategy;
        if self.entries.is_empty() {
            self.league = None
        }
        Ok(prev.item)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn used(&self) -> Counts {
        self.entries
            .iter()
            .fold(Counts::new(), |a, v| combined(&a, &v.materials))
    }
    fn total(&self, f: impl Fn(&Bill) -> Money) -> Money {
        let mut ex = Some(0.);
        let mut div = Some(0.);
        for entry in &self.entries {
            let m = f(&entry.bill);
            ex = ex.zip(m.ex).and_then(|(a, b)| super::costs::sum(a, b));
            div = div.zip(m.div).and_then(|(a, b)| super::costs::sum(a, b));
        }
        Money { ex, div }
    }
    pub(super) fn remaining(&self, req: &Request) -> super::Resources {
        let mut left = req.resources.clone();
        let paid = self.total(|v| v.shopping);
        for entry in &self.entries {
            for line in &entry.bill.lines {
                if let Some(q) = left.stock.get_mut(&line.name) {
                    *q = q.saturating_sub(line.quantity - line.purchase);
                }
            }
        }
        if let Some(cap) = left.cap.as_mut() {
            let amount = if left.in_divines { paid.div } else { paid.ex };
            *cap = amount
                .and_then(|v| super::costs::sum(*cap, -v))
                .unwrap_or(0.)
                .max(0.)
        }
        left
    }
    pub fn matches(&self, item: &Item, league: &str) -> bool {
        self.league.as_deref().is_none_or(|v| league == v)
            && self
                .entries
                .last()
                .is_none_or(|v| v.after == item.fingerprint())
    }
    pub(super) fn original(&self) -> Vec<Line> {
        self.prior
            .first()
            .map_or_else(Vec::new, |v| v.goals.protected(&v.item))
    }
    pub(super) fn receipt(
        &mut self,
        report: &Report,
        item: &Item,
        state: State,
        result: String,
    ) -> Result<()> {
        ensure!(
            self.matches(&report.item, &report.league)
                && self.review_state(&report.item, &report.request, &report.proof)?
                    == report.progress.state
                && self.entries.len() == report.progress.receipts.len(),
            "A newer step was recorded. Review the current item."
        );
        ensure!(
            self.entries.len() < 1000,
            "Session input limit. Keep your records and start a new session from the current item."
        );
        let step = report.progress.next.as_ref().context("No next step")?;
        self.prior.push(Prior {
            item: report.item.clone(),
            goals: report.request.goals.clone(),
            strategy: report.request.strategy.clone(),
            state: self.state.clone(),
        });
        self.entries.push(Receipt {
            number: self.entries.len() + 1,
            title: step.title.clone(),
            result,
            before: report.item.fingerprint(),
            after: item.fingerprint(),
            bill: step.bill.clone(),
            materials: step.quantities.clone(),
            recorded_at: crate::storage::now(),
        });
        self.state = state;
        self.league = Some(report.league.clone());
        Ok(())
    }
}

fn sequence(
    item: &Item,
    req: &Request,
    state: &State,
    proof: &Proof,
    op: &Operation,
) -> Vec<String> {
    use super::{Finale, Rarity};
    if let Some(plan) = &proof.selected {
        // Never present a future roll-dependent continuation as unconditional.
        let mut common = plan
            .paths
            .first()
            .map_or_else(Vec::new, |p| p.operations.clone());
        for path in &plan.paths {
            let count = common
                .iter()
                .zip(&path.operations)
                .take_while(|(a, b)| a == b)
                .count();
            common.truncate(count);
        }
        if plan.paths.iter().any(|p| p.operations.len() > common.len()) {
            common
                .push("Record the observed roll and use its matching continuation in Plan.".into());
        }
        return common;
    }
    if !req.strategy.risk || proof.status != Status::NoProof {
        return vec![];
    }
    const CHECK: &str = "Verify every required family and tier together. Stop on any unexpected change, insufficient funds or ambiguous selection.";
    const RECOVER: &str = "Recover each Rare miss before adding another line. Prefer the only removable line on its side, otherwise the uniquely lowest modifier level. Never guess a tie. A Lock preview must show exactly the unwanted line before Annulment.";
    const REVEAL: &str = "Check the Well of Souls for the exact missing tier. Reroll the offers at most once with Echoes. On a miss, confirm one marked line and clear only that mark with Light and an Orb of Annulment.";
    let mut v = Vec::<String>::new();
    if matches!(state.phase, Phase::Reveal | Phase::SecondReveal) {
        if state.phase == Phase::SecondReveal {
            v.push("No further reroll of this offer. At the Well, choose the exact target if offered. Otherwise confirm the single marked miss before Light and Annulment.".into());
        } else {
            v.push(REVEAL.into());
        }
        v.push(CHECK.into());
        return v;
    }
    if matches!(op, Operation::Bone { .. } | Operation::Light) {
        if matches!(op, Operation::Light) {
            v.push(
                "Remove only the verified mark. Recheck all five keepers on this same item.".into(),
            );
        }
        v.push("With five keepers and one open slot for the missing tier, use the selected Jawbone. Stop if the slot or marking differs.".into());
        v.push(REVEAL.into());
        v.push(CHECK.into());
        return v;
    }
    if state.phase == Phase::OpeningMiss {
        v.push("Set the first miss aside. Confirm a fresh matching Normal base and count its cost before trying again.".into());
    } else if state.miss.is_some() {
        v.push("Resolve the current removal first. Check the exact highlighted modifier. An unsafe preview or changed selection stops the route.".into());
    }
    if item.rarity == Rarity::Normal || state.phase == Phase::OpeningMiss {
        let opening = match super::wanted_side(item, &req.goals) {
            Some(super::Side::Prefix) => "prefix",
            Some(super::Side::Suffix) => "suffix",
            None => "modifier",
        };
        v.push(format!("Transmute. Keep a requested opening {opening}. Only an opening miss can use a separate matching base."));
    }
    if item.rarity != Rarity::Rare {
        if item.rarity == Rarity::Normal
            || route::can_augment_toward(item, &req.goals)
            || state.miss.is_some()
        {
            v.push("Augment only if an open Magic slot can add a needed modifier. On a miss, confirm the only removable line on that side. Use Dextral Annulment for a suffix or Sinistral for a prefix. Retry on the same item.".into());
        }
        if req.goals.final_rarity == Some(Rarity::Magic) {
            v.push(CHECK.into());
            return v;
        }
        v.push("Use a Regal Orb if targets remain and no Magic addition can help. A Rare item stays Rare.".into());
    }
    if item.affixes.len() < 5 {
        v.push("Until all goals hold or five lines are accepted, add missing groups one at a time. Restrict the side while both sides are open. Check the actual tier after every use.".into());
        if !item.fractured() {
            v.push("Optional fracture only when all four or five values are acceptable. The locked line is random.".into());
        }
    }
    v.push(RECOVER.into());
    if item.affixes.len() < 5
        && req.strategy.final_slot != Finale::Exalt
        && (item.spec.tags.iter().any(|t| t == "weapon") || item.spec.class == "Quiver")
    {
        v.push("If five keepers leave one eligible target and the planner confirms a Jawbone, desecrate only the open slot.".into());
        v.push(REVEAL.into());
    } else if !item.full() {
        v.push(
            "Use the chosen Exalt only for an eligible open slot. Recheck after each attempt."
                .into(),
        );
    }
    v.push(CHECK.into());
    v
}
pub(super) fn plan(
    item: &Item,
    req: &Request,
    proof: &Proof,
    book: &Book,
    journal: &Journal,
    warning: Option<&String>,
    cancel: &Cancel,
) -> Result<Progress> {
    cancel.check()?;
    let selected = journal.review_state(item, req, proof);
    let state = selected.as_ref().unwrap_or(&journal.state);
    let choice = if let Some(w) = warning {
        Err(anyhow::anyhow!("{w}"))
    } else if let Err(e) = &selected {
        Err(anyhow::anyhow!("{e}"))
    } else {
        route::next(item, req, proof, state, &journal.original())
            .and_then(|op| describe(item, req, state, op, book, proof))
    };
    let (next, stop) = match choice {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let ready = warning.is_none()
        && selected.is_ok()
        && !matches!(
            proof.status,
            Status::Incomplete | Status::Conflicting | Status::Satisfied
        );
    Ok(Progress {
        state: state.clone(),
        list: next
            .as_ref()
            .map_or_else(Vec::new, |step| sequence(item, req, state, proof, &step.op)),
        next,
        stop,
        receipts: journal.entries.clone(),
        used: journal.used(),
        consumed: journal.total(|b| b.consumed),
        purchased: journal.total(|b| b.shopping),
        can_aim: ready
            && (item.rarity == super::Rarity::Rare
                || item.rarity == super::Rarity::Magic
                    && !route::can_augment_toward(item, &req.goals)),
        can_fracture: ready && route::can_fracture(item, state, &req.goals),
        can_desecrate: ready && route::can_bone(item, state, &req.goals),
        remaining: book.resources.clone(),
    })
}

fn describe(
    item: &Item,
    req: &Request,
    state: &State,
    op: Operation,
    book: &Book,
    proof: &Proof,
) -> Result<Step> {
    let quantities = op.materials();
    let bill = book.price(&quantities);
    let caps = book.resources.cap.is_some() || book.resources.owned_only;
    let mut blocked = match bill.status {
        Funding::Excluded | Funding::Short | Funding::Over => Some(bill.status.label().into()),
        Funding::Stale | Funding::Unpriced if caps => {
            Some("A fresh quote is required to verify the remaining budget.".into())
        }
        _ => None,
    };
    if matches!(op, Operation::Forced { .. })
        && caps
        && proof
            .selected
            .as_ref()
            .is_some_and(|p| !p.worst.status.usable())
    {
        blocked =
            Some("The worst branch does not fit the remaining limits at these quotes.".into());
    }
    let missing = route::missing(item, &req.goals);
    let unwanted = || {
        item.affixes
            .iter()
            .find(|l| Some(&l.modifier.id) == state.miss.as_ref())
            .map(|l| l.modifier.label())
            .context("Identify the exact unwanted modifier")
    };
    let mut choices = vec![];
    let normal =
        "Verify the exact result. Stop on an unexpected change, missing highlight or price.";
    let pause = "Stop. Recheck the item instead of recording a different outcome.";
    let (instruction,check,miss)=match &op{
        Operation::Forced{material,method}=>{
            let r=recipe::legal(item,&req.goals,material)?;
            if *method==Method::Upgrade{
                choices=recipe::upgrade_roll(material).context("Unknown upgrade currency")?.pool(item)?;
            }else if *method==Method::Promote{
                choices.push(super::library().modifier(&item.base,r.modifier.as_deref().context("Expected an Essence outcome")?)?);
            }
            (format!("{} {}",r.requires,r.effect),r.check,pause.into())
        }
        Operation::Roll(roll)=>{
            choices=roll.pool(item)?;
            let side=roll.side.map_or("either open side",|v|if v==super::Side::Prefix{"prefixes only"}else{"suffixes only"});
            let intro=if roll.remove.is_some(){
                format!("Remove only {}. {} The replacement may land on either open side.",unwanted()?,if roll.erasure.is_some(){"Whittling plus Erasure is supported only by simulator evidence. Verify the unique highlight in game before paying."}else{"Verify this is the unique lowest eligible modifier level."})
            }else{
                format!("{} · add one modifier on {side}. Keep every earlier accepted line.",item.rarity.label())
            };
            let instruction=format!("{intro} Minimum modifier level {} with the family exception. {} eligible tiers.",roll.floor(),choices.len());
            let check=match roll.orb{
                Orb::Transmutation if item.base=="Greatsword" && super::SWORD.iter().all(|k|req.goals.hard().any(|g|g.family==super::alias(k)&&g.tier==Some(1)))=>"Keep any one of the three requested T1 physical prefixes.",
                Orb::Transmutation if super::wanted_side(item,&req.goals)==Some(super::Side::Prefix)=>"Keep a requested opening prefix. Check the family, tier and minimum.",
                Orb::Transmutation=>"Keep a requested opening modifier. Check the family, tier and minimum.",
                Orb::Augmentation=>"Check the new Magic affix. The first accepted modifier must stay unchanged.",
                Orb::Regal=>"Check promotion to Rare and exactly one new affix on the permitted side.",
                Orb::Exalted=>"Check that a single new Rare modifier filled an eligible slot.",
                Orb::Chaos=>"Check both sides for the replacement. Verify all keepers and fractures."
            };
            let miss=match roll.orb{
                Orb::Transmutation=>"Set the missed item aside. Only this opening can use a new base.",
                Orb::Augmentation=>"Only when the miss is the sole removable line on its side, use the matching Annulment Omen and retry on this item. Otherwise stop.",
                _=>"Do not add another line. Recover the miss first and stay on this Rare item."
            };
            (instruction,check.into(),miss.into())
        }
        Operation::Restart=>("Confirm another unmodified base with identical level, quality, implicit lines and sockets. Record its cost separately. The failed item is set aside.".into(),normal.into(),pause.into()),
        Operation::Strip{..}=>(format!("Use the side-specific Omen with an Orb of Annulment. The only removable line on that side must be {}.",unwanted()?),"Verify the unique highlight before spending. A plain Annulment can lose a keeper.".into(),"Retry on this same item. Stop if anything else changed.".into()),
        Operation::Fracture=>{
            choices=item.affixes.iter().map(|l|super::library().modifier(&item.base,&l.modifier.id)).collect::<Result<_>>()?;
            ("Confirm at least four fracturable modifiers and that every current value is acceptable. One random line locks permanently.".into(),"Record the observed fractured modifier after use. You cannot choose it before use.".into(),pause.into())
        }
        Operation::Lock=>(format!("Preview an ordinary Annulment to isolate {}. The Lock itself is consumed.",unwanted()?),"Inspect without applying. Any modification clears the preview.".into(),"A bad preview means stop. A verified Divine reroll can be considered separately.".into()),
        Operation::Inspect=>(format!("Does the preview remove exactly {} and nothing else?",unwanted()?),"No Annulment is spent during inspection.".into(),"Do not apply a bad preview.".into()),
        Operation::AnnulPreview=>(format!("Apply only the unchanged preview that removed {}.",unwanted()?),normal.into(),pause.into()),
        Operation::Divine=>("Accept a change to all eligible numeric values. Verify that every original tier, group, implicit and fracture survives. This clears the bad preview.".into(),"Paste the entire rerolled item. A new preview costs another Lock.".into(),pause.into()),
        Operation::Bone{ancient}=>(format!("Confirm a Rare weapon or quiver with five accepted lines, one free slot and no mark. {} Do not use on a full item.",if *ancient{"Ancient has a level-40 minimum."}else{"Preserved has no additional level floor."}),"Confirm the pending desecration. Do not select an unverified line.".into(),"Review the offered choices at the Well of Souls.".into()),
        Operation::Well=>{
            choices=super::eligible(item,None,0);
            (format!("Take only the exact required tier if offered · {}",missing.join(" · ")),"Record the actual marked line, or reroll the offers once with Echoes if available. Verify the mark.".into(),"If no target appears, confirm a single marked miss before Light. Stop on an unknown special modifier.".into())
        }
        Operation::Echo=>("Confirm the Omen is available for this reveal. Reroll the choices once.".into(),"Check the second offer. No further reroll of this reveal is allowed.".into(),"A selected miss needs a unique desecrated mark before removal.".into()),
        Operation::Light=>(format!("Confirm Omen of Light highlights only {}. Use it with one Orb of Annulment.",unwanted()?),"Verify exactly one mark is cleared and all five keepers remain.".into(),"Retry desecration on this same item. Stop if marking is absent or ambiguous.".into()),
    };
    Ok(Step {
        title: op.title(),
        confirmation: op.needs_highlight(),
        op,
        quantities,
        instruction,
        check,
        miss,
        choices,
        blocked,
        needs_price_ack: !bill.status.usable() || bill.stale,
        bill,
    })
}
