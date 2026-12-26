//! Precompute each material's price and stock terms. An operation is atomic.
//! When a cap is binding, the full compound cost must fit before consumption.
use super::Reason;
use crate::craft::planner::{Book, DIVINE, costs::decimal};
use rust_decimal::Decimal;
pub(super) struct Term {
    pub available: u32,
    pub ex: Option<f64>,
    pub fee: Option<u32>,
    cost: Option<Decimal>,
    excluded: bool,
}
impl Term {
    pub fn from(book: &Book, key: &str) -> Self {
        let r = &book.resources;
        let quote = book.quotes.get(key);
        Self {
            available: r.available(key),
            ex: quote.map(|q| q.ex),
            cost: quote
                .filter(|q| !q.stale || r.archive)
                .and_then(|q| decimal(q.ex)),
            excluded: r.excluded.contains(key),
            fee: r.fees.get(key).copied(),
        }
    }
}
pub(super) struct Basket {
    cap: Option<Decimal>,
    strict: bool,
    stock_only: bool,
    pub used: Vec<u32>,
    spent: Decimal,
}
impl Basket {
    pub fn new(book: &Book) -> Self {
        let r = &book.resources;
        let cap = r.cap.and_then(|v| {
            let n = decimal(v)?;
            if r.in_divines && v > 0. {
                n.checked_mul(decimal(
                    book.quotes
                        .get(DIVINE)
                        .filter(|q| !q.stale || r.archive)?
                        .ex,
                )?)
            } else {
                Some(n)
            }
        });
        Self {
            cap,
            strict: r.cap.is_some(),
            stock_only: r.owned_only,
            spent: Decimal::ZERO,
            used: vec![],
        }
    }
    pub fn reset(&mut self) {
        self.used.fill(0);
        self.spent = Decimal::ZERO;
    }
    pub fn pay(&mut self, inputs: &[usize], terms: &[Term]) -> Result<(), Reason> {
        self.used.resize(terms.len(), 0);
        let mut next = self.spent;
        for (i, &id) in inputs.iter().enumerate() {
            let t = &terms[id];
            if t.excluded {
                return Err(Reason::Excluded);
            }
            let already = inputs[..i].iter().filter(|v| **v == id).count() as u32;
            if self.used[id] + already < t.available {
                continue;
            }
            if self.stock_only {
                return Err(Reason::Stock);
            }
            if self.strict {
                let cap = self.cap.ok_or(Reason::Quote)?;
                if cap == Decimal::ZERO {
                    return Err(Reason::Cap);
                }
                next = next
                    .checked_add(t.cost.ok_or(Reason::Quote)?)
                    .ok_or(Reason::Quote)?;
                if next > cap {
                    return Err(Reason::Cap);
                }
            }
        }
        self.spent = next;
        for &id in inputs {
            self.used[id] += 1;
        }
        Ok(())
    }
}
