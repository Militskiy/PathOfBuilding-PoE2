use anyhow::Result;
use pob2_optimizer::{
    build, catalog, engine,
    snapshots::{self, Selection, Snapshot},
    stash, storage,
};
use rusqlite::{Connection, params};
use serde_json::json;
use std::path::Path;
pub const BOOTS: &str = include_str!("../../fixtures/craft-boots.txt");
pub const MAGIC: &str = include_str!("../../fixtures/magic-boots.txt");
pub fn setup(h: &Path) -> Result<(Connection, Snapshot)> {
    let mut db = storage::open(h, true)?;
    let xml = build::variant(engine::DEMO, &Default::default(), None, Some(65))?;
    let p = snapshots::local("Practice", "Sample", None, &xml, None)?;
    let s = snapshots::commit(&mut db, &p, None, &Selection::default().ticket(), 100)?.snapshot;
    let wallet = [
        "ex=4",
        "aug=1",
        "omen-of-sinistral-exaltation=1",
        "omen-of-dextral-exaltation=2",
        "essence-of-the-body=1",
    ]
    .map(String::from);
    stash::correct(
        &mut db,
        "Practice",
        "Currency",
        &stash::counts(&wallet)?,
        100,
    )?;
    std::fs::write(h.join("boots.txt"), BOOTS)?;
    std::fs::write(h.join("magic.txt"), MAGIC)?;
    let cat = Connection::open(catalog::path(h))?;
    cat.execute_batch(include_str!("../../src/catalog/schema.sql"))?;
    cat.execute_batch(r#"
        INSERT INTO records VALUES('source','','','{"version":"1.0.0.5.3"}');
        INSERT INTO records VALUES('base','boots','Rough Greaves','{"item_class":"Boots"}');
        INSERT INTO records VALUES('base','ring','Iron Ring','{"item_class":"Rings"}');
        INSERT INTO records VALUES('base','life','Essence of the Body','{"tags":["essence"],"release_state":"released","properties":{"description":"Upgrades a Magic item to a Rare item, adding a guaranteed modifier"}}');
        INSERT INTO pools VALUES('boots',1),('ring',1);
    "#)?;
    for (side, family, effect, level, group) in [
        (
            "prefix",
            "IncreasedLife",
            "+(10-39) to maximum Life",
            1,
            "IncreasedLife",
        ),
        (
            "prefix",
            "IncreasedLife",
            "+(80-99) to maximum Life",
            38,
            "IncreasedLife",
        ),
        ("prefix", "Mana", "+20 to maximum Mana", 1, "Mana"),
        ("prefix", "Armour", "+24 to Armour", 1, "Armour"),
        (
            "prefix",
            "Hybrid",
            "+(3-8) to maximum Energy Shield\n+(2-4) to Evasion Rating",
            1,
            "Hybrid",
        ),
        ("suffix", "Fire", "+(10-24)% to Fire Resistance", 1, "Fire"),
        ("suffix", "Cold", "+22% to Cold Resistance", 1, "Cold"),
        (
            "suffix",
            "OtherFire",
            "+(10-25)% to Chaos Resistance",
            1,
            "Fire",
        ),
        (
            "suffix",
            "Lightning",
            "+(10-20)% to Lightning Resistance",
            40,
            "Lightning",
        ),
        (
            "suffix",
            "Lightning",
            "+(30-40)% to Lightning Resistance",
            41,
            "Lightning",
        ),
    ] {
        let id = format!("{family}{}", if level == 38 { 6 } else { level });
        cat.execute(
            "INSERT INTO records VALUES('modifier',?,?,?)",
            params![
                id,
                family,
                json!({"text":effect,"groups":[group]}).to_string()
            ],
        )?;
        cat.execute(
            "INSERT INTO affixes VALUES(1,?,?,?,?,1)",
            params![side, family, id, level],
        )?;
    }
    Ok((db, s))
}
