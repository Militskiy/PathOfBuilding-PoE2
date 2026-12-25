//! Equipped totals, one-stat experiments and compound changes answer different
//! questions. Only a stable, identified no-op comparison may anchor a probe.
use crate::{
    build::{self, Layout},
    engine::{self, worker::Worker},
    gear::{self, Scenario},
    item::{self, Item, Stats},
    profiles::{self, Profile},
    runes::{self, Book},
    score,
    snapshots::{Origin, Snapshot},
    storage,
    trade::links::Window,
};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const RESISTANCES: [&str; 4] = ["fire", "cold", "lightning", "chaos"];
pub const PROBES: [(&str, &str, f64); 14] = [
    ("melee", "+1 to Level of all Melee Skills", 1.),
    ("attack_speed", "10% increased Attack Speed", 10.),
    ("physical_pct", "20% increased Physical Damage", 20.),
    (
        "flat_physical",
        "Adds 5 to 15 Physical Damage to Attacks",
        10.,
    ),
    ("spell_levels", "+1 to Level of all Spell Skills", 1.),
    ("cast_speed", "10% increased Cast Speed", 10.),
    ("spell_pct", "20% increased Spell Damage", 20.),
    ("life", "+50 to maximum Life", 50.),
    ("mana", "+50 to maximum Mana", 50.),
    ("speed", "10% increased Movement Speed", 10.),
    ("fire", "+10% to Fire Resistance", 10.),
    ("cold", "+10% to Cold Resistance", 10.),
    ("lightning", "+10% to Lightning Resistance", 10.),
    ("chaos", "+10% to Chaos Resistance", 10.),
];
fn preferences(profile: &Profile) -> Vec<Value> {
    let mut ranked = PROBES
        .iter()
        .filter_map(|(k, text, n)| {
            let weight = *profile.weights.get(*k)?;
            (weight != 0.).then_some((weight * n, k, text))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked
        .into_iter()
        .map(|(score, k, line)| json!({"stat":k,"modifier":line,"weighted_estimate":score}))
        .collect()
}
fn same(a: &engine::Stats, b: &engine::Stats) -> bool {
    a.skill == b.skill
        && a.skill_id == b.skill_id
        && a.weapon_set == b.weapon_set
        && a.level == b.level
        && a.slots == b.slots
        && a.active_slots == b.active_slots
}
fn probes(batch: &gear::Batch, slot: &str, warnings: &mut Vec<String>) -> Result<Value> {
    let equipped = batch.actual.as_ref().context("Missing equipped totals")?;
    let control = batch.rows.first().context("No control measurement")?;
    let before = control.before.as_ref().context("Unavailable control")?;
    let after = control.after.as_ref().context("Unavailable control")?;
    ensure!(
        control.excluded.is_none()
            && before.equivalent(after)
            && same(before, equipped)
            && control.slots == [slot],
        "The unchanged item altered the baseline, skill or equipment"
    );
    let damage = gear::same_skill(equipped, before)
        && before.stat("dps") > Some(0.)
        && equipped.stat("dps") > Some(0.);
    if !damage {
        warnings.push("Choose an enabled damaging skill for DPS comparisons.".into());
    }
    let mut tests = vec![];
    ensure!(
        batch.rows.len() == PROBES.len() + 1,
        "Incomplete diagnostic batch"
    );
    for (row, (key, line, _)) in batch.rows[1..].iter().zip(PROBES) {
        if let Some(message) = &row.excluded {
            warnings.push(format!("{key} • {message}"));
            continue;
        }
        let Some(after) = row.after.as_ref().filter(|a| {
            same(a, before)
                && row.before.as_ref().is_some_and(|b| before.equivalent(b))
                && row.slots == [slot]
        }) else {
            warnings.push(format!(
                "Skipped {key} because the comparison changed the control."
            ));
            continue;
        };
        let damage = damage && row.comparable_dps;
        let delta = gear::difference(before, after, damage);
        let pct = if damage {
            after
                .stat("dps")
                .map(|v| 100. * (v / before.stat("dps").unwrap() - 1.))
        } else {
            None
        };
        tests.push((
            pct.unwrap_or_default(),
            key,
            json!({"stat":key,"modifier":line,"delta":delta,"dps_pct":pct}),
        ));
    }
    tests.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = tests.first().filter(|t| t.0 > 0.).map(|t| t.1);
    Ok(
        json!({"ignored_socket_slots":[slot],"baseline":before,"best_dps_gain":best,
        "tests":tests.iter().map(|t|&t.2).collect::<Vec<_>>(),
        "scope":"One hypothetical modifier at a time. Craft eligibility and prices are independent."}),
    )
}
fn measure(
    xml: &str,
    layout: &Layout,
    skill: Option<&str>,
    engine: &mut Worker,
    warnings: &mut Vec<String>,
) -> Result<(engine::Stats, Option<Value>)> {
    let primary = skill
        .map(|s| layout.find(s))
        .transpose()?
        .or_else(|| layout.main_skill())
        .context("Choose an enabled primary gem")?;
    let control = [
        "Ring 1",
        "Ring 2",
        "Amulet",
        "Belt",
        "Gloves",
        "Helmet",
        "Boots",
        "Body Armour",
        "Ring 3",
    ]
    .into_iter()
    .filter_map(|slot| Some((slot, Item::parse(layout.slot(slot)?).ok()?)))
    .filter(|(_, i)| i.restricted.is_empty() && i.rarity != "Unique")
    .min_by_key(|(_, i)| !i.sockets.headers.is_empty());
    let mut cases = vec![];
    if let Some((slot, item)) = &control {
        let bare = item::without_sockets(&item.raw);
        cases.push(Scenario::single("control", slot, &bare));
        for (key, line, _) in PROBES {
            cases.push(Scenario::single(key, slot, &format!("{bare}\n{line}")));
        }
    }
    let batch = gear::evaluate(xml, skill, &cases, Some(engine))?;
    let equipped = batch.actual.as_ref().context("Missing equipped baseline")?;
    ensure!(
        equipped.weapon_set == layout.weapon_set
            && equipped.level == layout.level
            && equipped.skill == primary.name
            && (primary.skill_id.is_empty() || primary.skill_id == equipped.skill_id)
            && equipped.skill_disabled.is_none(),
        "PoB2 could not confirm the requested skill, level or weapon set"
    );
    warnings.extend(batch.warnings.iter().cloned());
    let sensitivity = if let Some((slot, _)) = control {
        probes(&batch, slot, warnings)
            .map_err(|e| warnings.push(e.to_string()))
            .ok()
    } else {
        warnings
            .push("No unrestricted armour or jewellery for a controlled stat comparison.".into());
        None
    };
    Ok((equipped.clone(), sensitivity))
}
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Target {
    pub target: f64,
    pub reason: String,
    pub current: Option<f64>,
    pub source: String,
    pub gap: Option<f64>,
    pub uncapped: Option<f64>,
    pub max: Option<f64>,
    pub overcap: Option<f64>,
}
pub type Targets = BTreeMap<String, Target>;
pub fn targets(
    profile: &Profile,
    measured: Option<&engine::Stats>,
    items: &BTreeMap<String, Item>,
    reference: Option<f64>,
) -> Targets {
    let mut required = Stats::new();
    for item in items.values() {
        for (k, v) in item.requirements.fields() {
            if v > 0 {
                let n = required.entry(k.into()).or_default();
                *n = n.max(f64::from(v));
            }
        }
    }
    if let Some(m) = measured {
        for key in ["strength", "dexterity", "intelligence"] {
            if let Some(n) = m.stat(&format!("required_{key}")).filter(|v| *v > 0.) {
                let value = required.entry(key.into()).or_default();
                *value = value.max(n);
            }
        }
    }
    let mut keys = profile
        .minimums
        .keys()
        .chain(required.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    keys.extend(RESISTANCES.map(str::to_owned));
    keys.into_iter()
        .map(|key| {
            let live = measured.and_then(|m| m.stat(&key));
            let current = live.or_else(|| profile.baseline.get(&key).copied());
            let source = if live.is_some() {
                "equipped PoB2"
            } else if current.is_some() {
                "manual baseline"
            } else {
                "unknown"
            };
            let extra = |suffix: &str| {
                let k = format!("{key}_{suffix}");
                if live.is_some() {
                    measured.and_then(|m| m.stat(&k))
                } else {
                    profile.baseline.get(&k).copied()
                }
            };
            let max = extra("max");
            let (target, reason) = if let Some(n) = required
                .get(&key)
                .filter(|n| Some(**n) >= profile.minimums.get(&key).copied())
            {
                (*n, "requirement")
            } else if let Some(n) = profile.minimums.get(&key) {
                (*n, "profile")
            } else {
                (reference.or(max).unwrap_or(75.), "resistance reference")
            };
            let gap = current.map(|v| (target - v).max(0.));
            let row = Target {
                target,
                reason: reason.into(),
                current,
                source: source.into(),
                gap,
                uncapped: extra("uncapped"),
                max,
                overcap: extra("overcap"),
            };
            (key, row)
        })
        .collect()
}
#[derive(Clone, Debug, Serialize)]
pub struct Need {
    pub without_slot: f64,
    pub needed: f64,
    pub target: f64,
    pub source: &'static str,
}
pub fn replacement(
    book: &Book,
    slot: &str,
    item: &Item,
    targets: &Targets,
) -> (Stats, BTreeMap<String, Need>) {
    let with = book.rolls(item, &runes::kind(item, slot));
    let (mut preserve, mut needs) = (Stats::new(), BTreeMap::new());
    for (key, target) in targets {
        let full = with.get(key).copied().unwrap_or_default();
        let bare = item.stat(key);
        if let Some(uncapped) = target.uncapped.or_else(|| {
            if RESISTANCES.contains(&key.as_str()) && target.source == "manual baseline" {
                target.current
            } else {
                None
            }
        }) {
            let without_slot = uncapped - full;
            let needed = (target.target - without_slot).max(0.);
            needs.insert(
                key.clone(),
                Need {
                    without_slot,
                    needed,
                    target: target.target,
                    source: "additive estimate from uncapped resistance",
                },
            );
            if full > 0. && needed > 0. {
                preserve.insert(key.clone(), full.min(needed));
            }
        } else if bare > 0. && target.current.is_none_or(|v| v - bare < target.target) {
            preserve.insert(key.clone(), bare);
        }
    }
    (preserve, needs)
}
pub fn category(slot: &str, item: Option<&Item>) -> String {
    if slot.starts_with("Ring ") {
        return "ring".into();
    }
    if let Some(i) = item.filter(|i| !i.kind.is_empty()) {
        return i.kind.clone();
    }
    if slot.starts_with("Weapon ") {
        return String::new();
    }
    slot.to_ascii_lowercase().replace(' ', "_")
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub slots: Vec<String>,
    pub skill: Option<String>,
    pub resistance_reference: Option<f64>,
}
#[derive(Serialize)]
struct Ranked {
    slot: String,
    name: String,
    substats: score::Grade,
    margin: f64,
    points_to_keep: f64,
    relevant_gaps: Vec<String>,
    preserve: Stats,
    replacement_needs: BTreeMap<String, Need>,
}
#[derive(Serialize)]
pub struct Report {
    pub targets: Targets,
    ranked_slots: Vec<Ranked>,
    pub skipped: BTreeMap<String, String>,
    #[serde(flatten)]
    summary: Value,
}
impl Report {
    pub fn points(&self, slot: &str) -> Option<f64> {
        self.ranked_slots
            .iter()
            .find(|r| r.slot == slot)?
            .substats
            .points
    }
}
pub fn inspect(
    db: &Connection,
    s: &Snapshot,
    book: &Book,
    opt: &Options,
    worker: Option<&mut Worker>,
    at: i64,
) -> Result<Value> {
    Ok(serde_json::to_value(analyze(
        db, s, book, opt, worker, at,
    )?)?)
}
pub fn analyze(
    db: &Connection,
    s: &Snapshot,
    book: &Book,
    opt: &Options,
    worker: Option<&mut Worker>,
    at: i64,
) -> Result<Report> {
    ensure!(
        opt.resistance_reference.is_none_or(f64::is_finite),
        "Choose a finite resistance reference"
    );
    let xml = s.current_xml()?;
    let doc = build::parse(&xml)?;
    let layout = Layout::read(&doc)?;
    let active = profiles::active_slots(&layout);
    let mut slots = opt.slots.clone();
    if slots.is_empty() {
        slots = active.clone();
        let more = layout
            .gear
            .keys()
            .filter(|n| !slots.contains(n))
            .cloned()
            .collect::<Vec<_>>();
        slots.extend(more);
    }
    let mut seen = BTreeSet::new();
    ensure!(
        slots
            .iter()
            .all(
                |n| (crate::snapshots::valid_slot(n, &layout) || layout.slot(n).is_some())
                    && seen.insert(n)
            ),
        "Choose distinct slots in the selected equipment set"
    );
    let mut warnings = s.warnings();
    let mut measured = None;
    let mut sensitivity = None;
    if !s.conflicts.is_empty() {
        warnings.push("Resolve gear conflicts before simulating.".into())
    } else if let Some(w) = worker
        && s.body.origin != Origin::Manual
    {
        match measure(&xml, &layout, opt.skill.as_deref(), w, &mut warnings) {
            Ok((stats, tests)) => {
                measured = Some(stats);
                sensitivity = tests;
            }
            Err(e) => warnings.push(e.to_string()),
        }
    }
    if measured.is_none() {
        warnings.push("Only recognized item rolls and profile estimates apply.".into())
    } else {
        warnings.retain(|w| !w.starts_with("Stats only."))
    }
    let profile = profiles::profile(db, s)?;
    let items = active
        .iter()
        .filter(|slot| !s.conflicts.contains(slot))
        .filter_map(|slot| {
            let mut i = Item::parse(layout.slot(slot)?).ok()?;
            i.kind = category(slot, Some(&i));
            Some((slot.clone(), i))
        })
        .collect::<BTreeMap<_, _>>();
    let targets = targets(
        &profile,
        measured.as_ref(),
        &items,
        opt.resistance_reference,
    );
    let rules = storage::rules(db)?;
    let mut ranked = vec![];
    let mut skipped = BTreeMap::new();
    let mut links = BTreeMap::new();
    for slot in &slots {
        if s.conflicts.contains(slot) {
            skipped.insert(slot.clone(), "Gear conflict".to_owned());
            continue;
        }
        if !active.contains(slot) {
            skipped.insert(
                slot.clone(),
                "Inactive weapon or unsupported utility slot".to_owned(),
            );
            continue;
        }
        let item = items.get(slot);
        let (preserve, needs) = item
            .map(|i| replacement(book, slot, i, &targets))
            .unwrap_or_default();
        let mut window = Window::current(&s.league, &category(slot, item), layout.level);
        window.minimums = preserve.clone();
        if slot == "Boots" {
            window.minimums.insert(
                "speed".into(),
                item.map_or(1., |i| (i.stat("speed") + 1.).max(1.)),
            );
        }
        if let Some(url) = window
            .links(None, &Stats::new(), &BTreeSet::new(), &BTreeSet::new())?
            .url
        {
            links.insert(slot, url);
        }
        let Some(i) = item else {
            skipped.insert(
                slot.clone(),
                if layout.slot(slot).is_some() || s.body.origin == Origin::Manual {
                    "Missing item text"
                } else {
                    "Empty"
                }
                .into(),
            );
            continue;
        };
        let grade = score::grade(i, &rules);
        let (Some(points), Some(keep)) = (grade.points, grade.keep) else {
            skipped.insert(
                slot.clone(),
                format!("{} ({}) is unrated", i.name, i.rarity),
            );
            continue;
        };
        let margin = ((points - keep) * 100.).round_ties_even() / 100.;
        let gaps = targets
            .iter()
            .filter_map(|(k, t)| {
                let grouped = score::grouped(&Stats::from([(k.clone(), 1.)]));
                let interest = rules.get(&grade.kind)?.stats.get(grouped.keys().next()?)?[1];
                (interest > 0. && t.gap > Some(0.)).then_some(k.clone())
            })
            .collect();
        ranked.push(Ranked {
            slot: slot.clone(),
            name: i.name.clone(),
            substats: grade,
            margin,
            points_to_keep: (-margin).max(0.),
            relevant_gaps: gaps,
            preserve,
            replacement_needs: needs,
        });
    }
    let priority = |r: &Ranked| {
        let band = match r.substats.band.as_str() {
            "dump" => 0,
            "review" => 1,
            _ => 2,
        };
        let urgent = band != 2
            && r.relevant_gaps
                .iter()
                .any(|k| targets[k].reason != "resistance reference");
        (band, !urgent)
    };
    ranked.sort_by(|a, b| {
        priority(a)
            .cmp(&priority(b))
            .then(a.margin.total_cmp(&b.margin))
            .then(b.relevant_gaps.len().cmp(&a.relevant_gaps.len()))
            .then(a.slot.cmp(&b.slot))
    });
    let weak: Vec<_> = ranked
        .iter()
        .filter(|r| r.margin < 0.)
        .map(|r| &r.slot)
        .collect();
    let set = build::active(doc.get_child("Items").unwrap(), "ItemSet", "activeItemSet")?;
    let summary = json!({"character":s.name,"league":s.league,"snapshot":storage::timestamp(s.synced),"imported_at":storage::timestamp(s.synced),
        "set_name":build::attr(set,"title"),"set_id":layout.item_set,"weapon_set":layout.weapon_set,"conflicts":s.conflicts,"profile":profile,
        "mode":if measured.is_some(){"PoB2"}else{"estimates"},"skill":measured.as_ref().map(|m|&m.skill),"equipped":measured,
        "sensitivity":sensitivity,"profile_estimates":preferences(&profile),"resistance_reference":opt.resistance_reference.unwrap_or(75.),
        "relevant_gaps_scope":"Scoring interests only. Check legal rolls for the exact base separately.",
        "weak_slots":weak,"trade_links":links,"warnings":warnings,
        "freshness":profiles::freshness(db,s,at)?,"linked_build":"cached"});
    Ok(Report {
        targets,
        ranked_slots: ranked,
        skipped,
        summary,
    })
}
