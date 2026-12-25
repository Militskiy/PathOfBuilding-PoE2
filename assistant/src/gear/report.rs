use super::{Comparison, ResultRow};
use crate::{
    engine::Stats,
    item,
    price::display,
    report::{self, Cell, Column, Row, Table},
};
fn pretty(key: &str) -> String {
    key.replace('_', " ")
}
fn signed(value: f64) -> String {
    if value.abs() < 0.00001 {
        "0".into()
    } else if value > 0. {
        format!("+{}", display(value))
    } else {
        display(value)
    }
}
pub fn summary(s: &Stats) -> String {
    let mut fields = vec![s.skill.clone(), format!("set {}", s.weapon_set)];
    for (key, label) in [
        ("dps", "DPS"),
        ("life", "life"),
        ("energy_shield", "ES"),
        ("speed", "% move"),
        ("spirit", "Spirit"),
    ] {
        if key == "dps" && s.skill_disabled.is_some() {
            continue;
        }
        if let Some(value) = s.stat(key) {
            fields.push(format!("{} {label}", display(value)))
        }
    }
    fields.join(" · ")
}
fn changes(v: &item::Stats) -> String {
    let values = v
        .iter()
        .filter(|(_, v)| v.abs() >= 0.00001)
        .map(|(key, value)| format!("{} {}", signed(*value), pretty(key)))
        .collect::<Vec<_>>();
    if values.is_empty() {
        "No measured change".into()
    } else {
        values.join(", ")
    }
}
fn detail(row: &ResultRow, actual: Option<&Stats>) -> String {
    let mut lines = Vec::new();
    if let Some(current) = actual {
        lines.push(format!("Equipped · {}", summary(current)));
        lines.push(
            current
                .values
                .iter()
                .filter(|(k, _)| k.as_str() != "dps" || current.skill_disabled.is_none())
                .map(|(k, v)| format!("{} {}", pretty(k), display(*v)))
                .collect::<Vec<_>>()
                .join(" · "),
        );
        if let Some(p) = &current.provenance {
            lines.push(format!(
                "PoB2 {} · pack {} · bridge {}",
                p.source, p.engine_hash, p.bridge
            ))
        }
    }
    if let Some(s) = &row.excluded {
        lines.push(s.clone())
    }
    if let (Some(a), Some(b)) = (&row.before, &row.after) {
        lines.push("Without socket effects on changed items".into());
        for (k, v) in &row.delta {
            if let (Some(start), Some(end)) = (a.stat(k), b.stat(k)) {
                lines.push(format!(
                    "{}   {} → {}   ({})",
                    pretty(k),
                    display(start),
                    display(end),
                    signed(*v)
                ));
            }
        }
        for (k, r) in &row.resistance {
            lines.push(format!(
                "{k} cap {}% · needs {}% from replacement · {}% still missing",
                display(r.cap),
                display(r.needed_to_cap),
                display(r.shortfall)
            ));
        }
        if row.planned.is_some() {
            lines.push(format!(
                "Planned sockets separately · {}",
                changes(&row.planned_delta)
            ))
        }
    } else if row.excluded.is_none() {
        lines.push(format!("Stats only · {}", changes(&row.added)))
    }
    lines.extend(row.lost.clone());
    lines.extend(row.unmet.clone());
    lines.extend(row.warnings.clone());
    lines.join("\n")
}
impl Comparison {
    pub fn table(&self, at: i64) -> Table {
        let mode = self
            .batch
            .actual
            .as_ref()
            .map(|s| format!("Equipped · {}", summary(s)))
            .unwrap_or_else(|| "Stats only · item modifier estimates".into());
        let mut table = Table {
            title: "Slot comparisons".into(),
            league: self.league.clone(),
            summary: format!("{} · revision {} · {mode}", self.name, self.revision),
            notes: self.batch.warnings.clone(),
            columns: vec![
                Column::text("Item", 160.).narrow(119.),
                Column::text("Replace", 94.).narrow(70.),
                Column::text("Result", 126.).narrow(87.),
                Column::number("Move %", 76.)
                    .narrow(54.)
                    .abbreviate(60., "MOVE"),
                Column::number("DPS", 89.).narrow(51.),
                Column::number("Life", 75.).narrow(50.),
                Column::number("ES", 70.).narrow(43.),
                Column::number("Grade", 70.).narrow(55.),
                Column::number("Value", 87.).narrow(65.),
            ],
            ..Table::default()
        };
        if self.batch.actual.is_some() {
            table.notes.push(
                "Changed slots exclude sockets. Open a row for totals, runes and requirements."
                    .into(),
            )
        }
        for (index, row) in self.batch.rows.iter().enumerate() {
            let drop = &self.drops[self.origins[index]];
            let stats = if self.batch.actual.is_some() {
                &row.delta
            } else {
                &row.added
            };
            let mut text = detail(row, self.batch.actual.as_ref());
            let mut warnings = row.warnings.clone();
            warnings.extend(drop.warnings.clone());
            warnings.extend(row.lost.clone());
            warnings.extend(row.unmet.clone());
            warnings.extend(row.excluded.clone());
            let delta = |key: &str, unit: &str| {
                let value = stats
                    .get(key)
                    .copied()
                    .filter(|_| row.excluded.is_none() && (key != "dps" || row.comparable_dps));
                Cell::amount(value, value.map(signed).unwrap_or_else(|| "–".into()), unit)
            };
            let score = drop.substats.points;
            let evidence = drop.value(at);
            let ex = drop.ex(at);
            let mut source = mode.clone();
            let original = evidence.and_then(|e| e.bands.first()).map(|band| {
                format!(
                    "{} {}",
                    display(band.median),
                    crate::price::unit(&band.unit)
                )
            });
            if let Some(e) = evidence {
                source = e.source.clone();
                let kind = if e.estimate {
                    "provider estimate"
                } else if e.broader {
                    "wider sample"
                } else {
                    "reviewed sample"
                };
                let freshness = if e.stale { "stale" } else { "observed" };
                let amounts = e
                    .bands
                    .iter()
                    .map(|b| format!("{} {}", display(b.median), crate::price::unit(&b.unit)))
                    .collect::<Vec<_>>()
                    .join(", ");
                text.push_str(&format!(
                    "\n{source} · {kind} · {amounts} · {freshness} {} ago · {} confidence",
                    e.age(at),
                    e.confidence
                ));
                if e.stale || e.wide_spread || e.estimate {
                    warnings.push(format!("Price is a {kind}. Recheck before acting."))
                }
            }
            let cells = vec![
                Cell::text(report::label(drop)).tip(&text),
                Cell::text(row.slots.join(", ")),
                Cell::badge(row.assessment()).tip(warnings.join("\n")),
                delta("speed", "%"),
                delta("dps", "DPS"),
                delta("life", "life"),
                delta("energy_shield", "ES"),
                Cell::amount(
                    score,
                    score.map(display).unwrap_or_else(|| "–".into()),
                    "points",
                ),
                Cell::amount(
                    ex,
                    ex.map(|v| format!("{} Ex", display(v)))
                        .or(original)
                        .unwrap_or_else(|| {
                            if drop.link(at).is_some() {
                                "Search".into()
                            } else {
                                "–".into()
                            }
                        }),
                    "ex",
                )
                .link(drop.link(at)),
            ];
            table.rows.push(Row {
                id: format!("{}-{}", drop.loot_id.unwrap_or_default(), row.key),
                loot_id: drop.loot_id,
                cells,
                expanded: true,
                detail: text,
                warnings,
                source,
                observed: evidence.map(|e| e.observed),
                ex_value: ex,
                original: evidence.map(|e| e.bands.clone()).unwrap_or_default(),
                extra_filter: drop.base.clone(),
                ..Row::default()
            })
        }
        table
    }
}
