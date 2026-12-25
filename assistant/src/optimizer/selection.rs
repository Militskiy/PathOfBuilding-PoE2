//! Keep exact coverage independent of the shortlist. When bounded, interleave
//! leaders across objectives instead of using a single preliminary score.
use super::{
    assessment::{ContextData, ResultRow, Swaps},
    fit,
    materials::Failure,
};
use crate::{
    money::{self, Amounts},
    stash::Balances,
};
use anyhow::Result;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct Pick {
    indices: Vec<usize>,
    score: f64,
    cost: Decimal,
    speed: f64,
    unknown: usize,
    deficit: f64,
    current: bool,
}
impl Pick {
    fn value(&self) -> f64 {
        if self.cost.is_zero() {
            self.score
        } else {
            self.score / money::number(self.cost)
        }
    }
}
enum Objective {
    Score,
    Value,
    Cost,
    Current,
    Owned,
    Speed,
    Nearest,
}
fn reduce(input: &mut Vec<Pick>, limit: usize, layouts: bool, final_pass: bool) {
    if input.len() <= limit {
        return;
    }
    use Objective::*;
    let goals = if layouts {
        vec![Current, Owned, Nearest, Cost, Speed, Value, Score]
    } else {
        vec![Score, Value, Cost, Nearest]
    };
    let mut ranked = vec![];
    for goal in goals {
        let mut order = (0..input.len())
            .filter(|&i| match goal {
                Current => input[i].current,
                Owned => input[i].cost.is_zero(),
                _ => true,
            })
            .collect::<Vec<_>>();
        let rank = |a: &usize, b: &usize| {
            let (x, y) = (&input[*a], &input[*b]);
            let improve = y.score.total_cmp(&x.score).then(x.cost.cmp(&y.cost));
            let gaps = x
                .unknown
                .cmp(&y.unknown)
                .then(x.deficit.total_cmp(&y.deficit));
            match goal {
                Current | Owned | Nearest => gaps.then(improve),
                Value => y
                    .cost
                    .is_zero()
                    .cmp(&x.cost.is_zero())
                    .then(y.value().total_cmp(&x.value()))
                    .then(improve),
                Cost => (x.unknown > 0 || x.deficit > 0.)
                    .cmp(&(y.unknown > 0 || y.deficit > 0.))
                    .then(x.cost.cmp(&y.cost))
                    .then(improve),
                Score => improve,
                Speed => y.speed.total_cmp(&x.speed).then(improve),
            }
            .then(x.indices.cmp(&y.indices))
        };
        if order.len() > limit {
            order.select_nth_unstable_by(limit, rank);
            order.truncate(limit);
        }
        if final_pass {
            order.sort_unstable_by(rank);
        }
        ranked.push(order);
    }
    let mut keep = BTreeSet::new();
    'outer: for i in 0..limit {
        for order in &ranked {
            if let Some(key) = order.get(i) {
                keep.insert(*key);
            }
            if final_pass && keep.len() >= limit {
                break 'outer;
            }
        }
    }
    let mut i = 0;
    input.retain(|_| {
        i += 1;
        keep.contains(&(i - 1))
    });
}
#[derive(Default)]
pub struct Scan {
    pub selected: usize,
    pub scanned: usize,
    pub possible: usize,
    pub examined: usize,
    pub scored: usize,
    pub affordable: usize,
    pub excluded: BTreeMap<String, usize>,
    pub missing: Balances,
    pub short: Vec<(Option<Decimal>, Value)>,
}
impl Scan {
    pub fn skip(&mut self, reason: &str) {
        *self.excluded.entry(reason.into()).or_default() += 1;
    }
    fn reject(&mut self, ctx: &ContextData<'_>, swaps: Swaps, prices: Amounts, failure: Failure) {
        let e = failure.reject;
        self.skip(e.reason);
        for (code, count) in failure.missing {
            let q = self.missing.entry(code).or_insert(count);
            *q = (*q).min(count);
        }
        if !matches!(
            e.reason,
            "insufficient balance" | "over cap" | "over budget"
        ) {
            return;
        }
        let b = &ctx.supply.budget;
        let over = |v: Option<Decimal>| {
            v.zip(e.cost)
                .map(|(limit, cost)| (cost - limit).max(Decimal::ZERO))
        };
        let (cap, total) = (over(b.limit), over(b.total));
        let short = if let Some(n) = e.short_by {
            Amounts::from([(
                b.unit.clone(),
                n.max(cap.unwrap_or_default())
                    .max(total.unwrap_or_default()),
            )])
        } else {
            e.short
        };
        let comparable = b.quote(&short).map(|n| {
            n.max(cap.unwrap_or_default())
                .max(total.unwrap_or_default())
        });
        if self.short.len() == 10
            && self
                .short
                .last()
                .is_some_and(|(v, _)| v.is_some() && (comparable.is_none() || comparable >= *v))
        {
            return;
        }
        self.short.push((
            comparable,
            json!({"swaps":swaps,"reason":e.reason,"prices":prices,"short_by":short,
            "comparable_shortfall":comparable,"over_cap_by":cap,"over_budget_by":total}),
        ));
        self.short.sort_by_key(|r| (r.0.is_none(), r.0));
        self.short.truncate(10);
    }
    pub fn run(
        ctx: &ContextData<'_>,
        mut assess: impl FnMut(Vec<ResultRow>) -> Result<()>,
    ) -> Result<Self> {
        const BATCH: usize = 64;
        let sockets = ctx.opt.sockets.is_some();
        let limit =
            (ctx.measured.is_some() && !ctx.opt.exhaustive).then_some(ctx.opt.simulation_limit);
        let mut picks = vec![];
        let mut batch = Vec::with_capacity(BATCH);
        let mut out = Self {
            possible: ctx.groups.possible().saturating_sub(1),
            ..Default::default()
        };
        if ctx.groups.protected > 0 {
            out.excluded
                .insert("protected gear".into(), ctx.groups.protected);
        }
        let max = if ctx.opt.exhaustive {
            usize::MAX
        } else {
            ctx.opt.combination_limit
        };
        for indices in ctx.groups.indexes().skip(1).take(max) {
            out.scanned += 1;
            let Some(basket) = ctx.basket(&indices)? else {
                out.skip("reused item");
                continue;
            };
            out.examined += 1;
            let order = match ctx.supply.order(&basket.used, basket.prices.clone()) {
                Ok(order) => order,
                Err(failure) => {
                    out.reject(ctx, basket.swaps, basket.prices, failure);
                    continue;
                }
            };
            // Only affordability and identity limit exhaustive simulation.
            // A negative preliminary estimate can still win after calculation.
            out.affordable += 1;
            let Some(limit) = limit else {
                let row = ctx.estimate(&indices, basket.swaps, order)?;
                if row.score > 0. && row.fit.deficits.is_empty() {
                    out.scored += 1
                }
                batch.push(row);
                out.selected += 1;
                if batch.len() == BATCH {
                    assess(std::mem::take(&mut batch))?;
                }
                continue;
            };
            let delta = ctx.delta(&indices);
            let projected = fit::project(&ctx.baseline, &delta);
            let effective = ctx.effective(&delta, &projected);
            let fit = fit::evaluate(
                &ctx.profile,
                &effective,
                None,
                &projected,
                &ctx.floors(&projected),
            )?;
            if fit.score > 0. && fit.deficits.is_empty() {
                out.scored += 1
            }
            let speed = delta.get("speed").copied().unwrap_or_default();
            let pick = Pick {
                indices,
                score: fit.score,
                cost: order.cost.cost,
                speed,
                unknown: fit.unknown_minimums.len(),
                deficit: fit.deficits.values().sum(),
                current: basket.swaps.is_empty(),
            };
            picks.push(pick);
            if picks.len() >= limit.saturating_mul(10).max(1024) {
                reduce(&mut picks, limit, sockets, false);
            }
        }
        if let Some(n) = limit {
            reduce(&mut picks, n, sockets, true);
            out.selected = picks.len();
            for chunk in picks.chunks(BATCH) {
                assess(
                    chunk
                        .iter()
                        .map(|p| ctx.bind(&p.indices))
                        .collect::<Result<_>>()?,
                )?;
            }
        } else if !batch.is_empty() {
            assess(batch)?
        }
        Ok(out)
    }
}
