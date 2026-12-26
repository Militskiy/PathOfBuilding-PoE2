use super::{
    Reason, TRIALS,
    funding::{Basket, Term},
};
use crate::craft::planner::{Book, Money, Quote, REPLACEMENT};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Distribution {
    pub mean: Money,
    pub median: Money,
    pub p90: Money,
    pub maximum: Money,
}
fn summary(mut values: Vec<f64>, book: &Book) -> Distribution {
    values.sort_unstable_by(f64::total_cmp);
    let at = |i: usize| book.totals(Some(values[i]));
    Distribution {
        mean: book.totals(Some(values.iter().sum::<f64>() / values.len() as f64)),
        median: at(values.len() / 2),
        p90: at(9 * values.len() / 10),
        maximum: at(values.len() - 1),
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MaterialUse {
    pub mean_used: f64,
    pub mean_buy: f64,
    pub total_used: u64,
    pub total_bought: u64,
    pub quote: Option<Quote>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Results {
    pub trials: usize,
    pub success: usize,
    pub interval: [f64; 2],
    pub reasons: BTreeMap<Reason, usize>,
    pub consumed: Option<Distribution>,
    pub purchases: Option<Distribution>,
    pub known_consumption: Distribution,
    pub known_purchases: Distribution,
    pub unpriced: BTreeSet<String>,
    pub stale: BTreeSet<String>,
    pub resources: BTreeMap<String, MaterialUse>,
    pub mean_paid_actions: f64,
    pub mean_replacements: f64,
    pub set_aside: usize,
    pub mean_gold: Option<f64>,
    pub success_cost_median: Option<Money>,
    pub success_cost_p90: Option<Money>,
}
impl Results {
    pub fn success_rate(&self) -> f64 {
        self.success as f64 / self.trials as f64
    }
    pub fn label(&self) -> String {
        let [lo, hi] = self.interval;
        format!(
            "{} / {} reached the target ({:.3}%). Sampling interval {:.3}–{:.3}% at 95% confidence.",
            self.success,
            self.trials,
            100. * self.success_rate(),
            100. * lo,
            100. * hi
        )
    }
}
#[derive(Default)]
pub(super) struct Collector {
    spent: Vec<f64>,
    bought: Vec<f64>,
    successes: Vec<f64>,
    used: Vec<u64>,
    purchased: Vec<u64>,
    reasons: BTreeMap<Reason, usize>,
    actions: u64,
    fees: u128,
    unknown_fees: bool,
    set_aside: usize,
}
impl Collector {
    pub fn complete(
        &mut self,
        why: Reason,
        basket: &Basket,
        terms: &[Term],
        paid: u16,
        set_aside: bool,
    ) {
        self.set_aside += usize::from(set_aside);
        *self.reasons.entry(why).or_default() += 1;
        self.actions += u64::from(paid);
        self.used.resize(terms.len(), 0);
        self.purchased.resize(terms.len(), 0);
        let mut price = 0.;
        let mut shopping = 0.;
        for (i, &n) in basket.used.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let t = &terms[i];
            let qty = n.saturating_sub(t.available);
            self.used[i] += u64::from(n);
            self.purchased[i] += u64::from(qty);
            if let Some(ex) = t.ex {
                price += f64::from(n) * ex;
                shopping += f64::from(qty) * ex;
            }
            if let Some(fee) = t.fee {
                self.fees += u128::from(qty) * u128::from(fee)
            } else if qty != 0 {
                self.unknown_fees = true
            }
        }
        self.spent.push(price);
        self.bought.push(shopping);
        if why == Reason::Success {
            self.successes.push(price)
        }
    }
    pub fn finish(mut self, names: &[String], book: &Book) -> Results {
        let mut unpriced = BTreeSet::new();
        let mut stale = BTreeSet::new();
        let mut missing_buy = false;
        let mut resources = BTreeMap::new();
        let trials = self.spent.len();
        debug_assert_eq!(trials, TRIALS);
        let n = trials as f64;
        for (i, &total_used) in self.used.iter().enumerate() {
            if total_used == 0 {
                continue;
            }
            let name = &names[i];
            let quote = book.quotes.get(name).cloned();
            let total_bought = self.purchased[i];
            if quote.is_none() {
                unpriced.insert(name.to_string());
                missing_buy |= total_bought != 0;
            }
            if quote.as_ref().is_some_and(|q| q.stale) {
                stale.insert(name.to_string());
            }
            resources.insert(
                name.to_string(),
                MaterialUse {
                    mean_used: total_used as f64 / n,
                    mean_buy: total_bought as f64 / n,
                    total_used,
                    total_bought,
                    quote,
                },
            );
        }
        let success = self.successes.len();
        self.successes.sort_unstable_by(f64::total_cmp);
        // Unsuccessful paths are censored. Do not rank only the winners.
        let success_cost = |rank: usize| {
            self.successes
                .get(rank)
                .filter(|_| unpriced.is_empty())
                .map(|x| book.totals(Some(*x)))
        };
        let p = success as f64 / n;
        let z = 1.959963984540054;
        let a = 1. + z * z / n;
        let center = (p + z * z / (2. * n)) / a;
        let half = z * (p * (1. - p) / n + z * z / (4. * n * n)).sqrt() / a;
        let known_consumption = summary(self.spent, book);
        let known_purchases = summary(self.bought, book);
        Results {
            trials,
            success,
            reasons: self.reasons,
            interval: [(center - half).max(0.), (center + half).min(1.)],
            consumed: unpriced.is_empty().then(|| known_consumption.clone()),
            purchases: (!missing_buy).then(|| known_purchases.clone()),
            mean_paid_actions: self.actions as f64 / n,
            set_aside: self.set_aside,
            mean_replacements: resources.get(REPLACEMENT).map_or(0., |v| v.mean_used),
            mean_gold: (!self.unknown_fees).then_some(self.fees as f64 / n),
            success_cost_median: success_cost(trials / 2 - 1),
            success_cost_p90: success_cost(9 * trials / 10 - 1),
            known_consumption,
            known_purchases,
            resources,
            unpriced,
            stale,
        }
    }
}

impl Results {
    pub fn spending(&self) -> [(&'static str, &Distribution); 2] {
        [
            (
                if self.consumed.is_some() {
                    "Consumption"
                } else {
                    "Known consumption only"
                },
                &self.known_consumption,
            ),
            (
                if self.purchases.is_some() {
                    "Shopping"
                } else {
                    "Known shopping only"
                },
                &self.known_purchases,
            ),
        ]
    }
    pub fn completion(&self) -> String {
        match (self.success_cost_median, self.success_cost_p90) {
            (Some(m), Some(p)) => format!("Spend by which 50% / 90% finished · {m} / {p}"),
            (Some(m), None) => format!("Spend by which 50% finished · {m}. P90 unavailable."),
            _ => "Cost to finish unknown. Too few complete paths or missing prices.".into(),
        }
    }
    pub fn usage(&self) -> String {
        let fees = self
            .mean_gold
            .map(|n| format!("{n:.2}"))
            .unwrap_or_else(|| "unknown".into());
        format!(
            "Per path · {:.2} actions · {:.3} replacements · gold {fees}. An opening miss set a base aside on {:.2}% of paths.",
            self.mean_paid_actions,
            self.mean_replacements,
            100. * self.set_aside as f64 / self.trials as f64
        )
    }
}
