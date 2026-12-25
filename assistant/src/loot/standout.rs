use super::{Action, Drop};
use crate::price::Band;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Leader {
    pub name: String,
    pub indices: Vec<usize>,
    pub median: f64,
    pub unit: String,
    pub ratio: f64,
    pub compared: usize,
    pub next_median: Option<f64>,
    pub ex_value: Option<f64>,
    pub next_ex_value: Option<f64>,
}
#[derive(Clone, Copy)]
struct Ask<'a> {
    row: &'a Drop,
    band: &'a Band,
    scale: f64,
}
impl Ask<'_> {
    fn median(&self) -> f64 {
        self.band.median * self.scale
    }
}
fn leading(mut asks: Vec<Ask<'_>>, converted: bool) -> Option<Leader> {
    if asks.len() < 2 {
        return None;
    }
    asks.sort_by(|a, b| b.median().total_cmp(&a.median()));
    let first = asks[0];
    let next = asks[1].median();
    let ratio = first.median() / next;
    let low = first.band.low? * first.scale;
    if first.row.action != Action::Sell
        || first.band.sample? < 3
        || !ratio.is_finite()
        || ratio < 2.
        || asks
            .iter()
            .skip(1)
            .any(|a| a.band.high.is_none_or(|v| v * a.scale >= low))
    {
        return None;
    }
    Some(Leader {
        name: first.row.name.clone(),
        indices: first.row.indices.clone(),
        median: first.band.median,
        unit: first.band.unit.clone(),
        ratio: (ratio * 100.).round() / 100.,
        compared: asks.len(),
        next_median: (!converted).then_some(next),
        ex_value: converted.then(|| first.median()),
        next_ex_value: converted.then_some(next),
    })
}
pub fn standout(rows: &[Drop], at: i64) -> Option<Leader> {
    let direct: Vec<_> = rows
        .iter()
        .filter_map(|row| Some((row, row.value(at)?)))
        .filter(|(r, e)| r.item.is_some() && e.direct())
        .collect();
    let mut groups = BTreeMap::<&str, Vec<Ask<'_>>>::new();
    for (row, e) in &direct {
        for band in &e.bands {
            groups.entry(&band.unit).or_default().push(Ask {
                row,
                band,
                scale: 1.,
            })
        }
    }
    let top = if groups.len() > 1 && direct.iter().all(|(_, e)| e.ex_value.is_some()) {
        let converted = direct
            .iter()
            .filter_map(|(row, e)| {
                let rate = e.rate.as_ref()?;
                Some(Ask {
                    row,
                    band: e.bands.iter().find(|b| b.unit == rate.unit)?,
                    scale: rate.ex,
                })
            })
            .collect();
        leading(converted, true)?
    } else {
        let mut leaders = groups.into_values().filter_map(|v| leading(v, false));
        let one = leaders.next()?;
        if leaders.next().is_some() {
            return None;
        }
        one
    };
    let winner = direct.iter().find(|(row, _)| row.indices == top.indices)?.1;
    if let Some(ex) = winner.ex_value
        && rows.iter().any(|r| r.ex(at).is_some_and(|v| v > ex))
    {
        return None;
    }
    Some(top)
}
