//! Prices never establish reachability. Quantities are native whole items.
//! Exchange values are always ex per one unit. No reverse-pair inference.
use super::{Cancel, library};
use crate::{market::exchange, price, storage};
use anyhow::{Context, Result, ensure};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub type Counts = BTreeMap<String, u32>;
pub const REPLACEMENT: &str = "Replacement base";
pub const ARTIFICER: &str = "Artificer's Orb";
pub const DIVINE: &str = "Divine Orb";
pub const EXALTED: &str = "Exalted Orb";
pub const ARCHIVE_LEAGUE: &str = "Conquerors of Wraeclast";
pub const ARCHIVE_AT: i64 = 1_798_214_400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Resources {
    /// An additional shopping cap. The value of owned, spent items is also reported.
    pub cap: Option<f64>,
    /// Optional manual valuation of the starting item. Always excluded from spend.
    pub starting_ex: Option<f64>,
    pub in_divines: bool,
    pub owned_only: bool,
    pub stock: Counts,
    pub reserve: Counts,
    pub excluded: BTreeSet<String>,
    /// Manual ex per material for the named league, kept local to this request.
    pub quotes: BTreeMap<String, f64>,
    pub league: Option<String>,
    pub fees: Counts,
    pub example: bool,
    pub archive: bool,
}
impl Resources {
    pub fn boots_example(league: &str) -> Self {
        Self {
            league: Some(league.into()),
            example: true,
            quotes: [
                (DIVINE, 100.),
                ("Essence of the Body", 3.),
                ("Greater Essence of the Body", 12.),
                (ARTIFICER, 1.),
                ("Desert Rune", 2.),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
            ..Default::default()
        }
    }
    pub fn check(&self, league: &str) -> Result<()> {
        ensure!(
            self.league.as_deref().is_none_or(|v| v == league),
            "Resources belong to a different league. Clear the previous stock and quotes."
        );
        ensure!(
            self.cap
                .is_none_or(|v| v.is_finite() && (0.0..=1e12).contains(&v)),
            "Check the budget"
        );
        ensure!(
            !self.archive || !self.example && league == ARCHIVE_LEAGUE,
            "The 25 December snapshot belongs to Conquerors of Wraeclast only. Do not mix leagues or scenarios."
        );
        ensure!(
            self.starting_ex
                .is_none_or(|n| n.is_finite() && (0.0..=1e12).contains(&n)),
            "Check the starting item value"
        );
        if self.starting_ex.is_some()
            || !self.stock.is_empty()
            || !self.quotes.is_empty()
            || !self.reserve.is_empty()
            || !self.fees.is_empty()
            || self.example
        {
            ensure!(
                self.league.is_some(),
                "Specify the league for your quotes, fees and inventory"
            );
        }
        let known = |n: &str| n == REPLACEMENT || library().materials.values().any(|(_, v)| v == n);
        for n in self
            .stock
            .keys()
            .chain(self.reserve.keys())
            .chain(self.fees.keys())
            .chain(self.quotes.keys())
            .chain(&self.excluded)
        {
            ensure!(
                known(n),
                "Unknown material. Use its exact catalog name or Replacement base"
            );
        }
        for (n, v) in &self.quotes {
            ensure!(
                *v >= 1e-10 && *v <= 1e10 && *n != EXALTED,
                "Use a positive Exalted price per material. One Exalted Orb is the unit."
            );
        }
        Ok(())
    }
    pub fn available(&self, name: &str) -> u32 {
        self.stock
            .get(name)
            .copied()
            .unwrap_or_default()
            .saturating_sub(self.reserve.get(name).copied().unwrap_or_default())
    }
    pub fn shown_cap(&self) -> String {
        self.cap.map_or("No cap".into(), |n| {
            format!("{n} {}", if self.in_divines { "div" } else { "ex" })
        })
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Quote {
    pub ex: f64,
    pub origin: String,
    pub basis: String,
    pub route: String,
    pub at: Option<i64>,
    pub stale: bool,
    pub buy: Option<f64>,
    pub sell: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub volume: Option<u64>,
}
impl Quote {
    fn fixed(ex: f64, origin: &str) -> Self {
        Self {
            ex,
            origin: origin.into(),
            basis: "Ex per unit".into(),
            route: "Direct".into(),
            at: None,
            stale: false,
            buy: None,
            sell: None,
            low: None,
            high: None,
            volume: None,
        }
    }
    pub fn label(&self) -> String {
        let at = self
            .at
            .map(storage::timestamp)
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        let spread = if let (Some(b), Some(s)) = (self.buy, self.sell) {
            format!(" · buy {b} / sell {s}")
        } else if let (Some(l), Some(h)) = (self.low, self.high) {
            format!(" · range {l}–{h}")
        } else {
            String::new()
        };
        format!(
            "{} · {} · {}{at}{spread}{}",
            self.origin,
            self.basis,
            self.route,
            if self.stale { " · STALE" } else { "" }
        )
    }
}
#[derive(Clone, Debug)]
pub struct Book {
    pub league: String,
    pub quotes: BTreeMap<String, Quote>,
    pub resources: Resources,
    pub warning: Option<String>,
}
impl Book {
    pub fn read(
        home: &Path,
        league: &str,
        res: &Resources,
        now: i64,
        cancel: &Cancel,
    ) -> Result<Self> {
        res.check(league)?;
        let mut book = Self {
            league: league.into(),
            quotes: BTreeMap::new(),
            resources: res.clone(),
            warning: None,
        };
        if res.archive {
            let quotes: BTreeMap<String, f64> = serde_json::from_slice(include_bytes!(
                "../../../data/crafting/prices-2026-12-25.json"
            ))?;
            for (name, ex) in quotes {
                let mut quote = Quote::fixed(ex, "Supplied snapshot");
                quote.basis = "Historical scenario".into();
                quote.at = Some(ARCHIVE_AT);
                quote.stale = now.saturating_sub(ARCHIVE_AT) >= price::BALLPARK;
                book.quotes.insert(name, quote);
            }
            book.warning=Some("25 Dec 2026 16:00 UTC · historical scenario only. Check fresh prices before spending.".into());
        } else if !res.example
            && let Err(e) = book.cached(home, now, cancel)
        {
            cancel.check()?;
            book.quotes.clear();
            book.warning = Some(format!("No exchange estimates. {e}"));
        }
        for (key, val) in &res.quotes {
            book.quotes.insert(
                key.clone(),
                Quote::fixed(
                    *val,
                    if res.example {
                        "Illustration only"
                    } else {
                        "Manual for this plan"
                    },
                ),
            );
        }
        book.quotes.insert(EXALTED.into(), Quote::fixed(1., "Unit"));
        cancel.check()?;
        Ok(book)
    }
    fn cached(&mut self, home: &Path, now: i64, cancel: &Cancel) -> Result<()> {
        let db = storage::open(home, false)?;
        let _read = db.unchecked_transaction()?;
        // The small bundled subset supplies IDs even before Get data has run.
        let names = library()
            .materials
            .iter()
            .map(|(k, (_, v))| (k.clone(), v.clone()))
            .collect::<exchange::Names>();
        let catalog = exchange::book(&db, &self.league, &names, now)?;
        let mut duplicates = BTreeSet::new();
        for row in catalog.values() {
            cancel.check()?;
            let Some(ex) = row.ex_value.filter(|v| valid(*v)) else {
                continue;
            };
            let Some(at) = row.observed.filter(|v| *v <= now) else {
                continue;
            };
            let name = match row.code.as_str() {
                "div" => DIVINE,
                "ex" => EXALTED,
                "chaos" => "Chaos Orb",
                _ => row
                    .item_id
                    .as_ref()
                    .and_then(|id| names.get(id))
                    .map_or(row.name.as_str(), String::as_str),
            };
            if name == REPLACEMENT || name == EXALTED || duplicates.contains(name) {
                continue;
            }
            // A direct two-sided override prices the purchase at the buy side.
            let manual = row.source == "manual" && row.quoted_at == Some(at);
            let quote = Quote {
                ex: if manual {
                    row.buy.filter(|v| valid(*v)).context("Invalid buy quote")?
                } else {
                    ex
                },
                origin: row.source.clone(),
                basis: if manual {
                    "Buy side".into()
                } else {
                    row.basis.clone()
                },
                route: if manual {
                    "Ex per unit".into()
                } else {
                    row.route.clone()
                },
                at: Some(at),
                stale: now.saturating_sub(at) >= price::BALLPARK,
                buy: manual.then_some(row.buy).flatten(),
                sell: manual.then_some(row.sell).flatten(),
                low: row.low,
                high: row.high,
                volume: row.volume,
            };
            if self.quotes.insert(name.into(), quote).is_some() {
                self.quotes.remove(name);
                duplicates.insert(name.to_string());
            }
        }
        if let Some(rate) = price::rate(&db, &self.league, "div", now)?
            && valid(rate.ex)
            && rate.observed <= now
            && self.quotes.get(DIVINE).is_none_or(|q| {
                q.stale || price::priority(&rate.source) > price::priority(&q.origin)
            })
        {
            let mut quote = Quote::fixed(rate.ex, &rate.source);
            quote.at = Some(rate.observed);
            quote.stale = now.saturating_sub(rate.observed) >= price::BALLPARK;
            quote.route = rate.route;
            self.quotes.insert(DIVINE.into(), quote);
        }
        Ok(())
    }
    pub fn totals(&self, ex: Option<f64>) -> Money {
        Money {
            ex,
            div: ex.and_then(|n| {
                if n == 0. {
                    Some(0.)
                } else {
                    self.quotes.get(DIVINE).map(|v| n / v.ex)
                }
            }),
        }
    }
    pub fn price(&self, counts: &Counts) -> Bill {
        let r = &self.resources;
        let mut spent = Some(Decimal::ZERO);
        let mut buy = Some(Decimal::ZERO);
        let mut gold = Some(0u64);
        let mut lines = vec![];
        let mut stale = false;
        let mut shortage = false;
        let mut purchase_stale = false;
        let mut forbidden = false;
        for (name, &quantity) in counts.iter().filter(|(_, n)| **n > 0) {
            let purchase = quantity.saturating_sub(r.available(name));
            let quote = self.quotes.get(name);
            let ex = quote.and_then(|q| decimal(q.ex));
            spent = spent
                .zip(ex)
                .and_then(|(a, v)| v.checked_mul(Decimal::from(quantity))?.checked_add(a));
            stale |= quote.is_some_and(|q| q.stale);
            forbidden |= r.excluded.contains(name);
            if purchase > 0 {
                shortage = true;
                buy = buy
                    .zip(ex)
                    .and_then(|(a, v)| v.checked_mul(Decimal::from(purchase))?.checked_add(a));
                gold = gold
                    .zip(r.fees.get(name))
                    .and_then(|(a, v)| a.checked_add(u64::from(*v) * u64::from(purchase)));
                purchase_stale |= quote.is_some_and(|q| q.stale);
            }
            lines.push(Expense {
                name: name.clone(),
                quantity,
                purchase,
                quote: quote.cloned(),
                fee_per_purchase: r.fees.get(name).copied(),
            });
        }
        let conversion = self.quotes.get(DIVINE).cloned();
        let cap = r.cap.and_then(|v| {
            let n = decimal(v)?;
            if r.in_divines && v > 0. {
                n.checked_mul(decimal(conversion.as_ref()?.ex)?)
            } else {
                Some(n)
            }
        });
        let missing_conversion = r.in_divines
            && r.cap.is_some_and(|v| v > 0.)
            && conversion.as_ref().is_none_or(|q| q.stale);
        let status = if forbidden {
            Funding::Excluded
        } else if r.owned_only && shortage {
            Funding::Short
        } else if !shortage {
            Funding::Owned
        } else if purchase_stale || (missing_conversion && conversion.is_some()) {
            Funding::Stale
        } else if buy.is_none() || r.cap.is_some() && cap.is_none() {
            Funding::Unpriced
        } else if cap.is_some_and(|c| buy.is_some_and(|b| b > c)) {
            Funding::Over
        } else if r.cap.is_some() {
            Funding::Fits
        } else {
            Funding::Priced
        };
        let consumed = self.totals(spent.and_then(|v| v.to_f64()));
        let shopping = self.totals(buy.and_then(|v| v.to_f64()));
        Bill {
            consumed,
            shopping,
            gold,
            status,
            lines,
            stale,
            conversion,
        }
    }
}
fn valid(v: f64) -> bool {
    (1e-10..=1e10).contains(&v)
}
pub(super) fn decimal(v: f64) -> Option<Decimal> {
    v.to_string().parse().ok()
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Money {
    pub ex: Option<f64>,
    pub div: Option<f64>,
}
pub fn amount(v: Option<f64>) -> String {
    v.map_or_else(
        || "unknown".into(),
        |x| {
            if x > 0. && x < 0.00001 {
                return format!("{x:.4e}");
            }
            format!("{x:.5}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .into()
        },
    )
}
impl std::fmt::Display for Money {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ex · {} div", amount(self.ex), amount(self.div))
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Expense {
    pub name: String,
    pub quantity: u32,
    pub purchase: u32,
    pub quote: Option<Quote>,
    pub fee_per_purchase: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Funding {
    Owned,
    Fits,
    Priced,
    Over,
    Unpriced,
    Short,
    Stale,
    Excluded,
}
impl Funding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Owned => "No purchases needed",
            Self::Fits => "Fits cap at these quotes",
            Self::Priced => "Priced estimate",
            Self::Over => "Over shopping cap",
            Self::Unpriced => "Cost unknown",
            Self::Short => "Insufficient unreserved stock",
            Self::Stale => "Stale estimate · refresh prices",
            Self::Excluded => "Material excluded",
        }
    }
    pub fn usable(self) -> bool {
        matches!(self, Self::Owned | Self::Fits | Self::Priced)
    }
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Bill {
    pub consumed: Money,
    pub shopping: Money,
    pub gold: Option<u64>,
    pub status: Funding,
    pub lines: Vec<Expense>,
    pub stale: bool,
    pub conversion: Option<Quote>,
}
impl Bill {
    pub fn detail(&self) -> String {
        if self.shopping.ex.is_none() && self.consumed.ex.is_none() {
            return format!("{} · see Materials for missing quotes", self.status.label());
        }
        format!(
            "{} · consumption {} · buy {} · gold {}",
            self.status.label(),
            self.consumed,
            self.shopping,
            self.gold
                .map_or_else(|| "unknown".into(), |n| n.to_string())
        )
    }
}
pub(super) fn sum(a: f64, b: f64) -> Option<f64> {
    decimal(a)?.checked_add(decimal(b)?)?.to_f64()
}
pub fn one(name: &str) -> Counts {
    [(name.into(), 1)].into()
}
pub fn combined(first: &Counts, second: &Counts) -> Counts {
    let mut result = first.clone();
    for (name, amount) in second {
        *result.entry(name.clone()).or_default() += amount;
    }
    result
}
