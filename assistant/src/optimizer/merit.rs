//! One set of orderings for a whole basket and a single replacement.
//! Ties use stable identities. Free options precede paid options by value.
use crate::money;
use rust_decimal::Decimal;
use std::cmp::Ordering;

pub(crate) struct Merit<'a, K: Ord + ?Sized> {
    pub score: f64,
    pub cost: Decimal,
    pub key: &'a K,
}
impl<K: Ord + ?Sized> Merit<'_, K> {
    pub fn overall(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then(self.cost.cmp(&other.cost))
            .then(self.key.cmp(other.key))
    }
    pub fn cheapest(&self, other: &Self) -> Ordering {
        self.cost.cmp(&other.cost).then_with(|| self.overall(other))
    }
    fn per_unit(&self) -> f64 {
        if self.cost.is_zero() {
            self.score
        } else {
            self.score / money::number(self.cost)
        }
    }
    pub fn value(&self, other: &Self) -> Ordering {
        other
            .cost
            .is_zero()
            .cmp(&self.cost.is_zero())
            .then_with(|| other.per_unit().total_cmp(&self.per_unit()))
            .then_with(|| self.overall(other))
    }
}
