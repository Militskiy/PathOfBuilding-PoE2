//! Single-addition crafting. All alternatives start from disposable copies
//! of the same XML. The only possible operation on the stash is a read.
mod alternatives;
mod opportunity;
pub mod planner;
mod pool;
pub use opportunity::{Prospect, assess};
pub use pool::base;
mod terms;
mod trials;
use crate::{
    build::Layout,
    engine::worker::Worker,
    gear::{self, Scenario},
    input,
    item::Item,
    loot::history,
    price, profiles, score,
    snapshots::Snapshot,
    stash, storage,
};
use alternatives::Alternatives;
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::PathBuf;
use terms::Costs;
use trials::Outcome;

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Prefix,
    Suffix,
}
impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Self::Prefix => "Prefix",
            Self::Suffix => "Suffix",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Prefix => Self::Suffix,
            Self::Suffix => Self::Prefix,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Prefix => "Omen of Sinistral Exaltation",
            Self::Suffix => "Omen of Dextral Exaltation",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Essence {
    Body,
    Mind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Ordinary,
    Omen(Side),
    Body,
    Mind,
}
impl Method {
    fn material(self, item: &Item) -> &'static str {
        match self {
            Self::Body => "Essence of the Body",
            Self::Mind => "Essence of the Mind",
            Self::Ordinary if item.rarity == "Magic" => "Orb of Augmentation",
            _ => "Exalted Orb",
        }
    }
    fn risk(self) -> &'static str {
        match self {
            Self::Body | Self::Mind => {
                "Consumes the Essence and promotes Magic to Rare. Verify the resulting roll and requirements."
            }
            Self::Omen(_) => {
                "Consumes both materials. The selected side still has a random family, tier and roll."
            }
            Self::Ordinary => {
                "Consumes one orb. An unwanted roll can fill the last opening on a side."
            }
        }
    }
}
#[derive(Default, Debug, Clone, clap::Args)]
pub struct Options {
    #[arg(group = "candidate")]
    pub item: Option<PathBuf>,
    #[arg(long, group = "candidate")]
    pub loot_id: Option<i64>,
    #[arg(long, group = "candidate")]
    pub stash_id: Option<i64>,
    #[arg(long, group = "candidate")]
    pub equipped: Option<String>,
    #[arg(long)]
    pub slot: Option<String>,
    #[arg(long)]
    pub base: Option<String>,
    #[arg(long)]
    pub unit: Option<String>,
    #[arg(long)]
    pub attempt: Option<String>,
    #[arg(long, group = "alternative")]
    pub replacement: Option<String>,
    #[arg(long, group = "alternative")]
    pub search: Option<String>,
    #[arg(long, requires = "search")]
    pub offer: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub reserve: u64,
    #[arg(long, group = "method")]
    pub omen: Option<Side>,
    #[arg(long, group = "method")]
    pub essence: Option<Essence>,
    #[arg(long)]
    pub omen_cost: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub reserve_omen: u64,
}
impl Options {
    fn method(&self) -> Result<Method> {
        ensure!(
            self.search.is_some() || self.offer.is_none(),
            "Use --search with --offer"
        );
        ensure!(
            self.search.is_none() || self.replacement.is_none(),
            "Choose one source of replacements"
        );
        ensure!(
            self.omen.is_none() || self.essence.is_none(),
            "Choose one method"
        );
        ensure!(
            self.omen.is_some() || self.omen_cost.is_none() && self.reserve_omen == 0,
            "Supply --omen first"
        );
        Ok(if let Some(side) = self.omen {
            Method::Omen(side)
        } else {
            match self.essence {
                Some(Essence::Body) => Method::Body,
                Some(Essence::Mind) => Method::Mind,
                None => Method::Ordinary,
            }
        })
    }
    fn candidate(&self, db: &Connection, s: &Snapshot, layout: &Layout) -> Result<(Item, Value)> {
        match (&self.item, self.loot_id, self.stash_id, &self.equipped) {
            (Some(path), None, None, None) => Ok((
                Item::parse(&input::read_text(path, 32768)?)?,
                json!({"source":"file"}),
            )),
            (None, Some(id), None, None) => {
                let d = history::get(db, &s.league, &s.name, id, true)?;
                Ok((
                    Item::parse(&d.item.context("Choose an equipment version")?.raw)?,
                    json!({"source":"loot","id":id}),
                ))
            }
            (None, None, Some(id), None) => {
                let r = stash::owned(db, &s.league, None)?
                    .into_iter()
                    .find(|r| r.id == id)
                    .context("No such accepted stash item in this league")?;
                Ok((r.item, json!({"source":"stash","id":id,"tab":r.tab})))
            }
            (None, None, None, Some(slot)) => {
                ensure!(
                    self.slot.as_ref().is_none_or(|v| v == slot),
                    "Equipped slot mismatch"
                );
                Ok((
                    Item::parse(
                        layout
                            .gear
                            .get(slot)
                            .context("Choose an equipped slot with full item text")?,
                    )?,
                    json!({"source":"equipped","slot":slot}),
                ))
            }
            _ => anyhow::bail!("Supply one item file, --loot-id, --stash-id or --equipped"),
        }
    }
}
pub struct Request<'a> {
    pub db: &'a Connection,
    pub catalog: Option<&'a Connection>,
    pub s: &'a Snapshot,
    pub options: &'a Options,
    pub skill: Option<&'a str>,
    pub at: i64,
}
impl Request<'_> {
    pub fn run(&self, worker: Option<&mut Worker>) -> Result<Value> {
        let options = self.options;
        let s = self.s;
        let method = options.method()?;
        let xml = s.current_xml()?;
        let layout = Layout::from_xml(&xml)?;
        let (mut item, source) = options.candidate(self.db, s, &layout)?;
        pool::base(&mut item, self.catalog, options.base.as_deref())?;
        let slots = gear::positions(&item, &layout);
        let slot = options
            .equipped
            .as_ref()
            .or(options.slot.as_ref())
            .or_else(|| (slots.len() == 1).then(|| &slots[0]))
            .map(String::as_str);
        ensure!(
            slot.is_none_or(|k| slots.iter().any(|a| a == k)),
            "Choose a compatible active slot from {slots:?}"
        );
        if options.stash_id.is_some() || options.loot_id.is_some() {
            ensure!(
                !layout
                    .gear
                    .iter()
                    .any(|(k, r)| Some(k.as_str()) != slot
                        && crate::item::fingerprint(r) == item.id()),
                "This copy is equipped in another slot"
            );
        }
        let profile = profiles::profile(self.db, s)?;
        let rules = storage::rules(self.db)?;
        let costs = Costs::read(self.db, s, options, &item, slot, self.at)?;
        let view = pool::resolve(&item, self.catalog, method)?;
        let mut alternatives =
            Alternatives::gather(self.db, s, &layout, &item, slot, &costs, self.at)?;
        let variants = trials::variants(&item, &view, &profile, &rules)?;
        let required = item.requirements.level.max(view.modifier_required_level);
        let mut warning = if slot.is_none() {
            Some(format!("Choose one compatible active slot from {slots:?}."))
        } else if !s.conflicts.is_empty() {
            Some("Resolve conflicting reports first.".into())
        } else if required > layout.level {
            Some(format!("Requires character level {required}."))
        } else if item.restricted("Unidentified") {
            Some("Identify the item before comparing.".into())
        } else {
            None
        };
        let mut mode = "unverified";
        let mut skill = self.skill.map(str::to_owned);
        let mut control = json!({});
        let mut outcomes = vec![];
        let mut qualifying = vec![];
        let mut warnings = vec![];
        if let Some(slot) = slot
            && warning.is_none()
        {
            let mut cases = vec![Scenario::single("control", slot, &item.raw)];
            for trial in variants.iter().take(3) {
                for projected in &trial.variants {
                    cases.push(Scenario::single(&trial.modifier.id, slot, &projected.raw))
                }
            }
            let start = cases.len();
            alternatives.add(&mut cases, slot);
            let batch = gear::evaluate(&xml, self.skill, &cases, worker)?;
            ensure!(batch.rows.len() == cases.len(), "Missing craft simulations");
            mode = if let Some(actual) = &batch.actual {
                skill = Some(actual.skill.clone());
                "PoB2"
            } else {
                "estimates"
            };
            warnings = batch.warnings;
            let first = &batch.rows[0];
            let base = match Outcome::evaluate(
                &profile,
                first,
                None,
                score::grade(&item, &rules).points,
            ) {
                Ok(result) => {
                    control = json!(result);
                    Some(result)
                }
                Err(e) => {
                    warning = Some(e.to_string());
                    None
                }
            };
            for (trial, rows) in variants.iter().zip(batch.rows[1..start].as_chunks::<2>().0) {
                let mut out = trial.detail();
                let mut valid = base.is_some();
                for (i, key) in ["low", "high"].into_iter().enumerate() {
                    match Outcome::evaluate(&profile, &rows[i], Some(first), trial.points[i]) {
                        Ok(result) => {
                            valid &= result.qualifying();
                            out[key] = json!(result)
                        }
                        Err(err) => {
                            valid = false;
                            out[key] = json!({"error":err.to_string()});
                            warning = Some("A projected roll could not be verified.".into())
                        }
                    }
                    out[key]["effect"] = json!(pool::endpoint(&trial.modifier.effect, i == 1));
                }
                if valid {
                    qualifying.push(&trial.modifier.family)
                }
                outcomes.push(out);
            }
            alternatives.compare(
                &costs,
                &profile,
                &batch.rows[start..],
                base.as_ref(),
                self.at,
            )?;
        }
        let (decision, mut guidance) = decide(
            &view,
            &costs,
            &alternatives,
            warning.as_deref(),
            !qualifying.is_empty(),
            mode,
        );
        let stop = "Stop after one attempt and reassess the actual item.";
        if decision == "try_once" {
            guidance.push(
                "Check losses, requirements, the opening, prices and material counts in game."
                    .into(),
            );
            guidance.push(stop.into());
        }
        let material = method.material(&item);
        let cost = match method {
            Method::Omen(side) => format!("1 {material} + 1 {}", side.name()),
            _ => format!("1 {material}"),
        };
        let market = price::quote_unique(self.db, &s.league, &item, self.at)?;
        let details = variants
            .iter()
            .map(trials::Trial::detail)
            .collect::<Vec<_>>();
        let mut crafting = json!(view);
        crafting["targets"] = json!(details);
        crafting["promising"] = json!(!details.is_empty());
        crafting["material"] = json!(material);
        let mut report = json!({
            "character":s.name,"league":s.league,"snapshot":s.synced,"revision":s.revision,"skill":skill,"mode":mode,
            "slot":slot,"slots":slots,"required_level":required,"character_level":layout.level,"base":item.base,
            "item_level":item.item_level,"rarity":item.rarity,"restricted":item.restricted,"candidate":source,"market":market,
            "substats":score::grade(&item,&rules),"sockets":"ignored on both sides of the tested slot",
            "conflicts":s.conflicts,"warning":warning,"warnings":warnings,"decision":decision,"guidance":guidance,
            "crafting":crafting,"blocked_groups":view.blocked_groups,"possible_upgrades":details,"qualifying_families":qualifying,
            "control":control,"outcomes":outcomes,"stop_condition":stop,"risk":method.risk(),
        });
        let mut extras = json!({"odds":{"probability":null,"guaranteed_modifier":view.guaranteed_modifier,"reason":"Roll probabilities are unknown."},
            "cost_per_attempt":cost,"budget":costs.supply,"unit":costs.unit,"material":material,"attempt_in_budget_units":costs.attempt,
            "replacement_in_budget_units":alternatives.selected_price,"plan_unit":costs.budget_unit,"attempt_in_plan_units":costs.priced,
            "alternatives":alternatives.view(slot.and_then(|key|layout.gear.get(key)),&control,&outcomes),
            "replacement_search":alternatives.evidence,"links":["https://repoe-fork.github.io/poe2/","https://www.poe2wiki.net/wiki/Crafting"]});
        report
            .as_object_mut()
            .unwrap()
            .append(extras.as_object_mut().unwrap());
        Ok(report)
    }
}
fn decide(
    view: &pool::View,
    costs: &Costs,
    alternatives: &Alternatives,
    warning: Option<&str>,
    qualified: bool,
    mode: &str,
) -> (&'static str, Vec<String>) {
    let hold = |s: &str| ("hold", vec![s.to_owned()]);
    match view.status {
        "unsupported" | "full" => return ("stop", vec![view.reason.clone()]),
        "open" => {}
        _ => return hold(&view.reason),
    }
    if view.redundant {
        return hold("The opposite side is full. Save the Omen and compare an ordinary orb.");
    }
    if costs.attempt.is_none() {
        return hold("Supply a price for the Omen in the comparison unit.");
    }
    if let Some(advice) = alternatives.advice {
        return ("compare_replacement", vec![advice.into()]);
    }
    let mut why = vec![];
    if let Some(message) = alternatives.caution {
        why.push(message.into())
    }
    if let Some(err) = &costs.problem {
        why.push(err.clone())
    }
    if view.evidence == "inferred" {
        why.push("Confirm the inferred openings with advanced labels first.".into())
    }
    if !costs.enough {
        why.push("No confirmed spare material after reserves.".into())
    }
    if let Some(message) = warning {
        why.push(message.into())
    }
    if mode != "PoB2" {
        why.push("Verify the candidate and both projected rolls in PoB2 before spending.".into())
    }
    if !qualified {
        why.push("No tested family measurably improves both the candidate and current gear at both endpoints while meeting minimums.".into())
    }
    if why.is_empty() {
        ("try_once", why)
    } else {
        ("hold", why)
    }
}
