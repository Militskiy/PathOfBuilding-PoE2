use anyhow::Result;
use pob2_optimizer::{
    engine,
    input::Batch,
    plans::{self, Plan},
    profiles,
    progression::Options,
    snapshots::{self, Selection, Snapshot, edits},
    stash, storage,
};
use rusqlite::Connection;
use serde_json::json;
use std::path::Path;
pub const CHOICES: &str = include_str!("../../fixtures/progression.json");
pub const L: &str = "Practice";
pub fn setup(h: &Path) -> Result<(Connection, Snapshot, Plan, Options)> {
    let mut db = storage::open(h, true)?;
    let p = snapshots::local(L, "Sample", None, engine::DEMO, None)?;
    let s = snapshots::commit(&mut db, &p, None, &Selection::default().ticket(), 100)?.snapshot;
    let s = edits::level(&mut db, &s, Some(65), 101)?;
    profiles::replace(
        &mut db,
        &s,
        &serde_json::from_str(include_str!("../../fixtures/progression-profile.json"))?,
        102,
    )?;
    let s = snapshots::require(&db, L, "Sample")?;
    let gear = Batch::supplied(include_str!("../../fixtures/progression-gloves.txt"))?;
    let batch = stash::stage(&mut db, L, "Gear", "file", gear, Default::default(), 103)?
        .batch
        .unwrap();
    stash::accept(&mut db, L, batch, None, 104)?;
    let now = storage::now();
    let plan = Plan::import(
        json!({"league":L,"slots":["Boots","Gloves"],
        "budget":{"unit":"ex","balances":{"ex":8},"reserve":{"ex":3},"cap":5,"convert":false},
        "assisted":{"future_level":80},"listings":[{"id":"step","item":include_str!("../../fixtures/progression-boots.txt"),
        "slots":["Boots"],"price":{"ex":3},"observed_at":storage::timestamp(now)}]}),
        &s,
        now,
    )?;
    plans::save(&mut db, &s, "maps", &plan, false, now)?;
    let options = Options {
        target: 75,
        unspent: 0,
        sockets: Some(2),
        per_kind: 8,
        actions: 6,
        choices: serde_json::from_str(CHOICES)?,
        skill: Some("Blade of Night".into()),
    };
    Ok((db, s, plan, options))
}
