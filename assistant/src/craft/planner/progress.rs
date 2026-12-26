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
impl Journal {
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
                && self.state == report.progress.state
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

fn sequence(item: &Item, req: &Request, state: &State, proof: &Proof) -> Vec<String> {
    if let Some(plan) = &proof.selected
        && state.miss.is_none()
        && state.phase == Phase::Work
    {
        return plan
            .paths
            .first()
            .map_or_else(Vec::new, |s| s.operations.clone());
    }
    if !req.strategy.risk || matches!(proof.status, Status::Conflicting) {
        return vec![];
    }
    let mut v = vec![];
    if item.rarity == super::Rarity::Normal || state.phase == Phase::OpeningMiss {
        v.push("Transmute. Keep a requested opening prefix. Only an opening miss can use a separate matching base.".into());
    }
    if item.rarity != super::Rarity::Rare {
        v.push("Augment once. On a missed suffix, confirm the sole removable suffix and retry after Dextral Annulment on this same item.".into());
        v.push("Regal with two accepted Magic affixes. A Rare item stays Rare.".into());
    }
    v.push("Add missing groups one at a time. Restrict the side while both sides are open. Check the actual tier after every use.".into());
    v.push("Recover a miss first. Prefer the only removable line on its side, otherwise the uniquely lowest modifier level. Never guess a tie.".into());
    v.push("Optional fracture only when all four or five values are acceptable. The locked line is random.".into());
    if req.strategy.final_slot != super::Finale::Exalt
        && (item.spec.tags.iter().any(|t| t == "weapon") || item.spec.class == "Quiver")
    {
        v.push("With five keepers, desecrate the final slot. Check the Well, reroll offers at most once or clear just the marked miss with Light.".into());
    } else {
        v.push(
            "Use only an eligible open slot. Exaltation cannot add a seventh ordinary affix."
                .into(),
        );
    }
    v.push("Verify every required family and tier together. Stop on any unexpected change, insufficient funds or ambiguous selection.".into());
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
    let state = &journal.state;
    let choice = if let Some(w) = warning {
        Err(anyhow::anyhow!("{w}"))
    } else {
        route::next(item, req, proof, state, &journal.original())
            .and_then(|op| describe(item, req, state, op, book, proof))
    };
    let (next, stop) = match choice {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e.to_string())),
    };
    Ok(Progress {
        state: state.clone(),
        next,
        stop,
        list: sequence(item, req, state, proof),
        receipts: journal.entries.clone(),
        used: journal.used(),
        consumed: journal.total(|b| b.consumed),
        purchased: journal.total(|b| b.shopping),
        can_fracture: route::can_fracture(item, state, &req.goals),
        can_desecrate: route::can_bone(item, state),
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
            if *method==Method::Promote{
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
                Orb::Augmentation=>"Remove only the missed side with its matching Annulment Omen, then augment the same item again.",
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
