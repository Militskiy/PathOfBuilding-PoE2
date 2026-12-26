//! One application, never repeated use on an unchanged or full item.
use super::{
    Bill, Book, Goals, Grade, Item, Line, Modifier, Operation, Orb, Progress, Rarity, Request,
    Roll, Side, alias, library,
    weights::{Evidence, Model},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExaltInput {
    pub family: Option<String>,
    pub tier: Option<u32>,
    pub side: Option<Side>,
    pub item_level: Option<u32>,
    pub remove: BTreeSet<String>,
    pub add: Vec<String>,
}
impl ExaltInput {
    pub fn edit(&self, item: &Item) -> Result<Item> {
        ensure!(
            item.rarity == Rarity::Rare,
            "Select a Rare item to check one Exalted Orb."
        );
        ensure!(
            self.add.len() <= 6 && self.remove.len() <= 6,
            "Too many hypothetical edits"
        );
        let mut copy = item.clone();
        for id in &self.remove {
            copy.remove(id)?;
        }
        if let Some(level) = self.item_level {
            copy.item_level = level;
        }
        for id in &self.add {
            copy.insert(Line::new(library().modifier(&copy.base, id)?, None)?)?;
        }
        copy.check_ready()?;
        Ok(copy)
    }
}
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Mass {
    pub pool: u64,
    pub family: u64,
    pub tier: u64,
    pub wanted: u64,
}
impl Mass {
    fn add(&mut self, entry: &PoolEntry, w: u32) {
        self.pool += u64::from(w);
        if entry.same {
            self.family += u64::from(w)
        }
        if entry.exact {
            self.tier += u64::from(w)
        }
        if entry.hit {
            self.wanted += u64::from(w)
        }
    }
    fn rates(&self, can_predict: bool) -> Rates {
        let any = self.family as f64 / self.pool as f64;
        let tier = self.tier as f64 / self.pool as f64;
        Rates {
            any,
            tier,
            given: (self.family > 0).then(|| tier / any),
            accepted: can_predict.then(|| self.wanted as f64 / self.pool as f64),
        }
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Rates {
    pub any: f64,
    pub tier: f64,
    pub given: Option<f64>,
    pub accepted: Option<f64>,
}
impl Rates {
    fn average(a: &Self, b: &Self) -> Self {
        let any = (a.any + b.any) * 0.5;
        let tier = (a.tier + b.tier) * 0.5;
        Self {
            any,
            tier,
            given: (any > 0.).then(|| tier / any),
            accepted: a.accepted.zip(b.accepted).map(|(x, y)| (x + y) * 0.5),
        }
    }
    pub fn label(&self) -> String {
        format!(
            "Any tier {} · target and tier {} · tier given family {}",
            percent(Some(self.any)),
            percent(Some(self.tier)),
            percent(self.given)
        )
    }
}
pub fn percent(value: Option<f64>) -> String {
    match value {
        Some(0.) => "0%".into(),
        Some(1.) => "100%".into(),
        Some(v) if v < 0.00001 => "<0.001%".into(),
        Some(v) if v > 0.99999 => ">99.999%".into(),
        Some(v) => format!("{:.3}%", 100. * v),
        None => "unknown".into(),
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct PoolEntry {
    pub id: String,
    pub side: Side,
    pub same: bool,
    pub exact: bool,
    pub hit: bool,
    pub weight: Option<u32>,
    pub alternate: Option<u32>,
    pub provisional: bool,
    /// Source, public modifier key and its original tier in the pinned class file.
    pub provenance: Option<(&'static str, String, u32)>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Odds {
    pub roll: Roll,
    pub floor: u32,
    pub price: Bill,
    pub entries: Vec<PoolEntry>,
    pub mass: Option<Mass>,
    pub inferred: Option<Mass>,
    pub primary: Option<Rates>,
    pub alternate: Option<Rates>,
    pub side_first: Option<Rates>,
    pub exclusion: Option<String>,
    pub unavailable: Option<String>,
}
impl Odds {
    fn compute(
        item: &Item,
        goals: Option<&Goals>,
        target: &Modifier,
        roll: Roll,
        book: &Book,
        model: Option<&Model>,
    ) -> Self {
        let mut value = Self {
            price: book.price(&roll.materials()),
            floor: roll.floor(),
            roll,
            entries: vec![],
            mass: None,
            inferred: None,
            primary: None,
            alternate: None,
            side_first: None,
            exclusion: None,
            unavailable: None,
        };
        let basis = match value.roll.prepared(item) {
            Ok(held) => held,
            Err(e) => {
                value.unavailable = Some(e.to_string());
                return value;
            }
        };
        let pool = super::eligible(&basis, value.roll.side, value.floor);
        if pool.is_empty() {
            value.unavailable = Some("The selected side or ordinary pool is full.".into());
            return value;
        }
        value.exclusion = if basis.blocked(target) {
            Some("An occupied modifier or group blocks the family.".into())
        } else if basis.open(target.side) == 0 {
            Some(format!("{} side is full.", target.side.label()))
        } else if value.roll.side.is_some_and(|s| s != target.side) {
            Some("The selected Omen excludes the requested side.".into())
        } else if target.level > basis.item_level {
            Some(format!("This tier needs ilvl {}.", target.level))
        } else if !pool.iter().any(|m| m.id == target.id) {
            Some(format!(
                "This tier falls below level {} and a higher member remains eligible.",
                value.floor
            ))
        } else {
            None
        };
        // An unknown numeric distribution cannot be inferred from tier weight.
        let predicts = goals.is_some_and(|gs| gs.hard().all(|g| !g.total && g.roll.is_none()));
        let mut all = Mass::default();
        let mut other = Mass::default();
        let mut sides = [Mass::default(), Mass::default()];
        let compare = model.is_some_and(Model::has_alternate);
        for m in pool {
            let row = PoolEntry {
                id: m.id.clone(),
                side: m.side,
                same: m.family == target.family,
                exact: m.id == target.id,
                hit: goals.is_some_and(|g| value.roll.accepts(item, g, m)),
                weight: model.map(|w| w.weight(m, false)),
                alternate: model.filter(|_| compare).map(|w| w.weight(m, true)),
                provisional: model.is_some_and(|w| w.provisional(m)),
                provenance: model.map(|w| w.provenance(m)),
            };
            if let Some(v) = row.weight {
                all.add(&row, v);
                sides[usize::from(m.side == Side::Suffix)].add(&row, v);
            }
            if let Some(v) = row.alternate {
                other.add(&row, v)
            }
            value.entries.push(row);
        }
        if all.pool > 0 {
            value.primary = Some(all.rates(predicts));
            value.mass = Some(all);
            if other.pool > 0 {
                value.alternate = Some(other.rates(predicts));
                value.inferred = Some(other);
            }
            if sides.iter().all(|s| s.pool > 0) {
                value.side_first = Some(Rates::average(
                    &sides[0].rates(predicts),
                    &sides[1].rates(predicts),
                ))
            }
        }
        value
    }
    pub fn selected_rate(&self) -> Option<f64> {
        self.primary.as_ref().and_then(|v| v.accepted)
    }
    pub fn label(&self) -> String {
        if let Some(reason) = &self.unavailable {
            return reason.clone();
        }
        let mut s = self.primary.as_ref().map_or_else(
            || "Incomplete weight table · estimates unknown".into(),
            Rates::label,
        );
        if let Some(alt) = &self.alternate {
            s.push_str(&format!("\nAlternate · {}", alt.label()));
        }
        if let Some(split) = &self.side_first {
            s.push_str(&format!("\nEven side first · {}", split.label()));
        }
        if let Some(note) = &self.exclusion {
            s.push_str(&format!("\n{note}"));
        }
        s
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub target: &'static Modifier,
    pub rows: Vec<Odds>,
    pub side_options: Vec<SideOption>,
    pub evidence: Option<Evidence>,
    pub level: u32,
    pub affixes: Vec<Line>,
}
/// Cost of one identical addition with different Omen choices. No result here
/// authorizes spending or changes the operation selected in the route.
#[derive(Clone, Debug, Serialize)]
pub struct SideOption {
    pub roll: Roll,
    pub primary: Option<Rates>,
    pub alternate: Option<Rates>,
    pub unavailable: Option<String>,
    pub exclusion: Option<String>,
    pub price: Bill,
}
impl SideOption {
    pub fn name(&self) -> String {
        match self.roll.side {
            None => format!("{} · no Omen", self.roll.name()),
            Some(side) => format!(
                "{} + {}",
                self.roll.name(),
                super::omen(
                    side,
                    if self.roll.orb == Orb::Regal {
                        "Coronation"
                    } else {
                        "Exaltation"
                    }
                )
            ),
        }
    }
    pub fn detail(&self) -> String {
        if let Some(reason) = &self.unavailable {
            return reason.clone();
        }
        let mut line = format!(
            "Stat and tier {} · {}",
            percent(self.primary.as_ref().map(|r| r.tier)),
            self.price.detail()
        );
        if let Some(v) = self.primary.as_ref().and_then(|r| r.accepted) {
            line.push_str(&format!(" · any accepted {}", percent(Some(v))));
        }
        if let Some(reason) = &self.exclusion {
            line.push_str(&format!(" · {reason}"))
        }
        line
    }
}
fn target(item: &Item, goals: &Goals, selection: Option<&ExaltInput>) -> Result<&'static Modifier> {
    let choice = goals.hard().find(|g| !g.total && !g.met(item));
    if let Some(options) = selection
        && let Some(f) = &options.family
    {
        return library().tier(&item.base, alias(f), options.tier.unwrap_or(1));
    }
    let fallback = || {
        item.pool()
            .iter()
            .find(|m| !item.blocked(m) && item.open(m.side) > 0)
            .or_else(|| item.pool().first())
            .context("No ordinary modifier to check")
    };
    let g = choice.or_else(|| goals.targets.iter().find(|g| !g.total));
    let m = g.map(|v| v.definition(item)).unwrap_or_else(fallback)?;
    if let Some(t) = selection.and_then(|v| v.tier) {
        library().tier(&item.base, &m.family, t)
    } else {
        Ok(m)
    }
}
fn compare(
    item: &Item,
    goals: &Goals,
    roll: Roll,
    user: Option<&ExaltInput>,
    book: &Book,
) -> Result<Comparison> {
    let model = Model::for_item(item);
    let mut goal = target(item, goals, user)?;
    // For an active step choose an eligible goal, not a closed side from an
    // earlier phase. A direct one-use query always retains the user's target.
    if user.is_none()
        && let Ok(rows) = roll.pool(item)
    {
        for g in goals.hard().filter(|g| !g.total && !g.met(item)) {
            if let Some(m) = rows
                .iter()
                .find(|m| g.possible(m) && roll.accepts(item, goals, m))
            {
                goal = m;
                break;
            }
        }
    }
    let rows = Grade::ALL
        .into_iter()
        .map(|grade| {
            let mut r = roll.clone();
            r.grade = grade;
            Odds::compute(item, user.is_none().then_some(goals), goal, r, book, model)
        })
        .collect();
    let mut side_options = vec![];
    if matches!(roll.orb, Orb::Exalted | Orb::Regal) {
        for side in [None, Some(Side::Prefix), Some(Side::Suffix)] {
            for grade in Grade::ALL {
                let mut other = roll.clone();
                other.side = side;
                other.grade = grade;
                let v = Odds::compute(
                    item,
                    user.is_none().then_some(goals),
                    goal,
                    other,
                    book,
                    model,
                );
                side_options.push(SideOption {
                    roll: v.roll,
                    primary: v.primary,
                    alternate: v.alternate,
                    price: v.price,
                    unavailable: v.unavailable,
                    exclusion: v.exclusion,
                });
            }
        }
    }
    Ok(Comparison {
        side_options,
        target: goal,
        rows,
        evidence: model.map(Model::info),
        level: item.item_level,
        affixes: item.affixes.clone(),
    })
}
#[derive(Clone, Debug, Serialize)]
pub struct OddsReport {
    pub exalt: Option<Comparison>,
    pub error: Option<String>,
    pub current: Option<Comparison>,
    pub event: String,
}
pub(super) fn estimate(
    item: &Item,
    req: &Request,
    p: &Progress,
    book: &Book,
    warning: Option<&String>,
) -> OddsReport {
    let mut report = OddsReport {
        exalt: None,
        error: None,
        current: None,
        event: String::new(),
    };
    if let Some(w) = warning {
        report.error = Some(w.clone());
        return report;
    }
    let mut exalt = Roll::new(Orb::Exalted, Grade::Ordinary);
    exalt.side = req.exalt.side;
    if item.rarity == Rarity::Rare {
        match req
            .exalt
            .edit(item)
            .and_then(|draft| compare(&draft, &req.goals, exalt, Some(&req.exalt), book))
        {
            Ok(v) => report.exalt = Some(v),
            Err(e) => report.error = Some(e.to_string()),
        }
    }
    if let Some(step) = &p.next {
        report.event=match &step.op{
            Operation::Roll(roll)=>{
                report.current=compare(item,&req.goals,roll.clone(),None,book).ok();
                let active=report.current.as_ref().and_then(|v|v.rows.iter().find(|r|r.roll.grade==roll.grade));
                let primary=active.and_then(Odds::selected_rate);
                let mut s=format!("Estimated chance of an accepted modifier · {}",percent(primary));
                if let Some(other)=active.and_then(|v|v.alternate.as_ref()).and_then(|r|r.accepted){s.push_str(&format!(" · alternative {}",percent(Some(other))));}
                if let Some(split)=active.and_then(|v|v.side_first.as_ref()).and_then(|r|r.accepted){s.push_str(&format!(" · equal side chances {}",percent(Some(split))));}
                if primary.is_none(){s.push_str(". No complete weights or numeric roll distribution.")}
                if roll.remove.is_some(){s.push_str(" Conditional on the exact highlighted removal.")}
                s
            }
            Operation::Forced{method:super::Method::Upgrade,..}=>format!("Guaranteed under the displayed rules. All {} possible tiers pass replay. The actual modifier is random.",step.choices.len()),
            Operation::Forced{..}=>"All legal outcomes satisfy this step of the replayed proof. Specific numeric rolls have unknown odds.".into(),
            Operation::Fracture=>"Every eligible line was accepted. Which one fractures is random. Individual probabilities are unknown.".into(),
            Operation::Well|Operation::Echo|Operation::Bone{..}=>"Reveal probabilities are unknown. Ordinary Exalted Orb weights do not apply.".into(),
            Operation::Lock|Operation::Inspect|Operation::Divine=>"No verified distribution for this preview or reroll.".into(),
            Operation::Strip{..}|Operation::Light|Operation::AnnulPreview=>"Only proceed after verifying the single removable line. Do not assign odds to an ambiguous preview.".into(),
            Operation::Restart=>"A new base gives a new attempt. No progress is assumed.".into()
        }
    }
    report
}
