//! Character preferences belong to the player. They rank alternatives and
//! describe goals, never amend the imported XML or the calculator output.
use crate::{
    build::{self, Layout},
    item::{self, Item, Stats},
    runes,
    snapshots::{self, Body, Origin, Snapshot, edits},
    storage,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const CORE: [&str; 10] = [
    "Weapon 1",
    "Weapon 2",
    "Helmet",
    "Body Armour",
    "Gloves",
    "Boots",
    "Ring 1",
    "Ring 2",
    "Amulet",
    "Belt",
];
pub fn weapon_suffix(set: u32) -> &'static str {
    match set {
        2 => " Swap",
        3 => " Set 3",
        _ => "",
    }
}
pub fn active_slots(layout: &Layout) -> Vec<String> {
    let mut list = CORE
        .map(|n| {
            if n.starts_with("Weapon ") {
                format!("{n}{}", weapon_suffix(layout.weapon_set))
            } else {
                n.to_owned()
            }
        })
        .to_vec();
    if layout.gear.contains_key("Ring 3") {
        list.push("Ring 3".into());
    }
    list
}
pub fn active(slot: &str, layout: &Layout) -> bool {
    !slot.starts_with("Weapon ")
        || matches!(
            slot.strip_suffix(weapon_suffix(layout.weapon_set)),
            Some("Weapon 1" | "Weapon 2")
        )
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub weights: Stats,
    pub baseline: Stats,
    pub minimums: Stats,
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        for map in [&self.weights, &self.minimums, &self.baseline] {
            ensure!(
                map.len() <= 500
                    && map.iter().all(|(k, n)| !k.trim().is_empty()
                        && k.len() <= 128
                        && !k.chars().any(char::is_control)
                        && n.is_finite()
                        && n.abs() <= 1e12),
                "Expected finite weights, minimums and baseline numbers"
            );
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    pub weights: Stats,
    pub baseline: Stats,
    pub minimums: Stats,
    pub reasons: Vec<String>,
    pub overrides: Settings,
}
impl Profile {
    pub fn score(&self, stats: &Stats, measured: bool) -> f64 {
        stats
            .iter()
            .filter(|(k, _)| !measured || !offence(k))
            .map(|(k, n)| n * self.weights.get(k).copied().unwrap_or_default())
            .sum()
    }
}
pub fn offence(key: &str) -> bool {
    matches!(
        key,
        "melee"
            | "attack_speed"
            | "flat_physical"
            | "physical_pct"
            | "flat_elemental"
            | "flat_chaos"
            | "elemental_pct"
            | "damage"
            | "accuracy"
            | "crit"
            | "crit_bonus"
            | "dps"
            | "spell_damage"
            | "cast_speed"
            | "skill_level"
            | "skill_levels"
            | "skill_speed"
            | "crit_chance"
            | "damage_pct"
            | "spell_levels"
            | "spell_pct"
            | "projectile_levels"
            | "elemental_attacks"
            | "dps_pct"
    )
}
pub(crate) fn manual_body(notes: &Value) -> Result<Body> {
    ensure!(notes.is_object(), "Supply character notes as a JSON object");
    let level = notes["build"]
        .get("level")
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string())
                .parse::<u32>()
        })
        .transpose()?
        .unwrap_or(1);
    ensure!((1..=100).contains(&level), "Invalid starting level");
    // A structural container for player reports. It has no chosen class,
    // passive allocation or invented skill and cannot be simulated.
    let xml = format!(
        r#"<PathOfBuilding2><Build targetVersion="0_1" level="{level}" mainSocketGroup="1"/><Items activeItemSet="1"><ItemSet id="1" weaponSet="1"/></Items><Skills activeSkillSet="1"><SkillSet id="1"/></Skills><Tree activeSpec="1"><Spec nodes=""/></Tree></PathOfBuilding2>"#
    );
    let body = Body {
        digest: item::hash(&xml),
        xml,
        origin: Origin::Manual,
        link: None,
        totals: None,
        warnings: vec!["Partial player notes. Sync a complete build for simulation.".into()],
    };
    Ok(body)
}
pub fn start(
    db: &mut Connection,
    league: &str,
    name: &str,
    notes: &Value,
    at: i64,
) -> Result<Snapshot> {
    snapshots::check_key(league, name)?;
    let body = manual_body(notes)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure!(
        snapshots::get(&tx, league, name)?.is_none(),
        "This character already exists"
    );
    tx.execute(
        "INSERT INTO builds(league,name,revision,synced,body) VALUES(?,?,1,?,?)",
        params![league, name, at, serde_json::to_string(&body)?],
    )?;
    tx.execute(
        "INSERT INTO profiles(league,name,notes) VALUES(?,?,?)",
        params![league, name, notes.to_string()],
    )?;
    edits::record(&tx, league, name, at, "first import", json!({}))?;
    storage::touch(&tx, league, at)?;
    let result = snapshots::require(&tx, league, name)?;
    tx.commit()?;
    Ok(result)
}
pub fn settings(db: &Connection, s: &Snapshot) -> Result<Settings> {
    let data: Option<String> = db
        .query_row(
            "SELECT settings FROM profiles WHERE league=? AND name=?",
            params![s.league, s.name],
            |r| r.get(0),
        )
        .optional()?;
    let out: Settings = data
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    out.validate()?;
    Ok(out)
}
pub fn notes(db: &Connection, s: &Snapshot) -> Result<Value> {
    let value: Option<String> = db
        .query_row(
            "SELECT notes FROM profiles WHERE league=? AND name=?",
            params![s.league, s.name],
            |r| r.get(0),
        )
        .optional()?;
    Ok(value
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_else(|| json!({})))
}
pub fn replace(db: &mut Connection, s: &Snapshot, settings: &Settings, at: i64) -> Result<()> {
    settings.validate()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    edits::bump(&tx, s)?;
    tx.execute("INSERT INTO profiles(league,name,settings) VALUES(?,?,?) ON CONFLICT(league,name) DO UPDATE SET settings=excluded.settings",
        params![s.league,s.name,serde_json::to_string(settings)?])?;
    edits::record(&tx, &s.league, &s.name, at, "profile", json!(settings))?;
    tx.commit()?;
    Ok(())
}
pub fn passive_names(db: &Connection, s: &Snapshot) -> Result<Vec<String>> {
    let key = format!("passive-names/{}", item::hash(&s.body.digest));
    let map = storage::load::<BTreeMap<u32, String>>(db, &key)?.unwrap_or_default();
    let root = build::parse(&s.body.xml)?;
    let tree = build::active_tree(&root)?;
    Ok(build::attr(tree, "nodes")
        .unwrap_or_default()
        .split(',')
        .filter_map(|n| {
            let id = n.trim().parse::<u32>().ok()?;
            map.get(&id)
                .or_else(|| s.body.totals.as_ref()?.passive_names.get(&id.to_string()))
                .cloned()
        })
        .collect())
}
pub fn profile(db: &Connection, s: &Snapshot) -> Result<Profile> {
    let layout = Layout::from_xml(&s.current_xml()?)?;
    let mut weights = Stats::from([
        ("life".into(), 0.1),
        ("speed".into(), 0.8),
        ("chaos".into(), 0.15),
        ("fire".into(), 0.2),
        ("cold".into(), 0.2),
        ("lightning".into(), 0.2),
    ]);
    let mut reasons =
        vec!["Life, movement speed and resistances start with general-purpose weights.".to_owned()];
    let mut evidence = passive_names(db, s)?;
    let unresolved = evidence.is_empty();
    for skill in &layout.skills {
        evidence.push(skill.name.clone());
        evidence.extend(skill.supports.iter().cloned());
    }
    if s.body.origin == Origin::Manual {
        evidence.extend(
            notes(db, s)?["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_owned)),
        );
    }
    for (slot, text) in &layout.gear {
        if slot.starts_with("Weapon ")
            && active(slot, &layout)
            && !s.conflicts.contains(slot)
            && let Ok(i) = Item::parse(text)
        {
            evidence.push(i.base);
        }
    }
    let matches = |words: &[&str]| {
        evidence
            .iter()
            .filter(|s| {
                s.split(|c: char| !c.is_alphabetic())
                    .any(|w| words.iter().any(|key| key.eq_ignore_ascii_case(w)))
            })
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let melee = matches(&[
        "sword",
        "axe",
        "mace",
        "spear",
        "eviscerate",
        "slash",
        "melee",
        "slam",
        "quarterstaff",
        "blade",
        "dagger",
    ]);
    if !melee.is_empty() {
        for (k, v) in [
            ("melee", 10.),
            ("attack_speed", 0.8),
            ("flat_physical", 1.),
            ("physical_pct", 0.1),
            ("mana_leech", 1.),
        ] {
            weights.insert(k.into(), v);
        }
        reasons.push(format!(
            "Melee evidence from {melee}. Check the physical damage assumption."
        ));
    }
    let casting = matches(&["spell", "sorcery", "wand", "staff", "fireball"]);
    if !casting.is_empty() {
        weights.insert("mana".into(), 0.08);
        weights.insert("intelligence".into(), 0.2);
        reasons.push(format!(
            "Casting evidence from {casting}. Mana and Intelligence may help."
        ));
    }
    if unresolved {
        reasons.push(
            "No passive names resolved. Numeric node IDs alone do not establish intent.".into(),
        )
    }
    let overrides = settings(db, s)?;
    weights.extend(overrides.weights.clone());
    Ok(Profile {
        weights,
        baseline: overrides.baseline.clone(),
        minimums: overrides.minimums.clone(),
        reasons,
        overrides,
    })
}

pub fn freshness(db: &Connection, s: &Snapshot, at: i64) -> Result<Value> {
    let latest: Option<i64> = db.query_row(
        "SELECT max(stamp) FROM journal WHERE league=? AND name=?",
        params![s.league, s.name],
        |r| r.get(0),
    )?;
    let origin = s.body.origin.label();
    let observed = if s.body.origin == Origin::Manual {
        notes(db, s)?["observed_at"]
            .as_str()
            .and_then(|v| storage::parse_time(v).ok())
    } else {
        Some(s.synced)
    };
    let age = observed.map(|v| at.saturating_sub(v) as f64 / 3600.);
    Ok(
        json!({"source":origin,"observed":observed.map(storage::timestamp),"age_hours":age,
        "stale":age.is_none_or(|v|!(0.0..=24.).contains(&v)),"checked":false,
        "snapshot_level":Layout::from_xml(&s.body.xml)?.level,"gear_conflicts":s.conflicts,
        "local_update":storage::timestamp(latest.unwrap_or(s.synced).max(s.synced))}),
    )
}
pub fn show(db: &Connection, s: &Snapshot, raw: bool, at: i64) -> Result<Value> {
    let notes = notes(db, s)?;
    let xml = s.current_xml()?;
    let root = build::parse(&xml)?;
    let layout = Layout::read(&root)?;
    let imported = Layout::from_xml(&s.body.xml)?;
    let mut equipped = json!({});
    let mut socketed = json!({});
    let mut items = json!({});
    let mut reports = json!({});
    let mut incomplete = vec![];
    for slot in active_slots(&layout) {
        equipped[&slot] = Value::Null;
        if s.body.origin == Origin::Manual
            && layout.slot(&slot).is_none()
            && !s.reported.contains_key(&slot)
        {
            equipped[&slot] = notes["items"][&slot].as_str().unwrap_or("Unknown").into();
            incomplete.push(slot);
        }
    }
    let book = runes::Book::offline();
    for (slot, text) in layout.gear.iter().chain(&layout.jewels) {
        if let Ok(i) = Item::parse(text) {
            equipped[slot] = json!(i.name);
            let names = book.layout(&i, &runes::kind(&i, slot)).names;
            if !names.is_empty() {
                socketed[slot] = json!(names)
            }
            if raw {
                items[slot] = json!(i)
            }
        } else {
            incomplete.push(slot.clone());
        }
    }
    for (slot, r) in &s.reported {
        reports[slot] = json!({"source":r.source,"reported_at":storage::timestamp(r.reported),
            "confirmed_at":r.confirmed.map(storage::timestamp),"purchase_id":r.receipt});
    }
    let set = build::active(
        root.get_child("Items").context("Missing equipment")?,
        "ItemSet",
        "activeItemSet",
    )?;
    let mut build = json!(root.get_child("Build").unwrap().attributes);
    if s.body.origin == Origin::Manual
        && let Some(attrs) = notes["build"].as_object()
    {
        for (k, v) in attrs {
            if k != "level" {
                build[k] = v.clone()
            }
        }
    }
    let fresh = freshness(db, s, at)?;
    let mut out = json!({"name":s.name,"league":s.league,"revision":s.revision,"updated":fresh["local_update"],
        "imported_at":fresh["observed"],"origin":s.body.origin.label(),"linked_build":"cached","freshness":fresh,"build":build,
        "set_name":build::attr(set,"title"),"set_id":layout.item_set,"skill_set":layout.skill_set,"weapon_set":layout.weapon_set,
        "equipped":equipped,"socketed":socketed,"skills":layout.skills,"passive_names":passive_names(db,s)?,
        "incomplete":incomplete,"conflicts":s.conflicts,"duplicate_slots":s.duplicate_slots,"reported_slots":reports,
        "manual_level":s.level_report,"level_conflict":s.level_report.as_ref().filter(|l|l.conflict).map(|l|json!({"imported":imported.level,"reported":l.level})),
        "notes":notes["notes"],"profile":profile(db,s)?,"pasted":s.manual.keys().collect::<Vec<_>>(),"warnings":s.warnings()});
    if raw {
        out["character_page"] = json!(crate::snapshots::bookmark::get(db, &s.league, &s.name)?);
        out["gear"] = items;
        out["imported"] = json!(imported.gear);
        out["reports"] = json!(s.reported);
    }
    Ok(out)
}
pub fn result(s: &Snapshot) -> Result<Value> {
    let summary = s.summary()?;
    Ok(
        json!({"name":s.name,"league":s.league,"level":summary.level,"revision":s.revision,
        "conflicts":s.conflicts,"duplicate_slots":s.duplicate_slots,"warnings":summary.warnings,"linked_build":"cached"}),
    )
}
