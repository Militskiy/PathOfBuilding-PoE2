//! Build the offline projection of the native SQLite catalog. No network.
//! Usage: cargo run --example craft_catalog -- HOME OUTPUT
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::ZlibEncoder};
use mlua::{Lua, LuaSerdeExt, Table};
use pob2_optimizer::catalog;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

const CLASSES: &[&str] = &[
    "Amulet",
    "Belt",
    "Body Armour",
    "Boots",
    "Bow",
    "Buckler",
    "Claw",
    "CrestShield",
    "Crossbow",
    "Dagger",
    "Flail",
    "Focus",
    "Gloves",
    "Helmet",
    "One Hand Axe",
    "One Hand Mace",
    "One Hand Sword",
    "Quiver",
    "Ring",
    "Sceptre",
    "Spear",
    "Staff",
    "Talisman",
    "Targe",
    "TowerShield",
    "Two Hand Axe",
    "Two Hand Mace",
    "Two Hand Sword",
    "Wand",
    "Warstaff",
];

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let home = args.next().context("Pass the local catalog home")?;
    let output = args.next().context("Pass the projection filename")?;
    let db = catalog::require(Path::new(&home))?;
    let (version, provenance): (String, String) = db.query_row(
        "SELECT name,data FROM records WHERE kind='source' AND id='repoe'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Resolve only exact metadata paths from the fork's generated Lua table.
    // Read it at projection time so the planner does not initialise PoB at runtime.
    let lua = Lua::new();
    let input =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/Data/Essence.lua"))?
            .replace("\r\n", "\n");
    let essence_sha = hex::encode(Sha256::digest(input.as_bytes()));
    let source: Table = lua
        .load(&input)
        .eval()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut essences = BTreeMap::new();
    let mut augments = BTreeMap::new();
    let mut descriptions = BTreeMap::new();
    let mut bases = BTreeMap::new();
    let mut pools = BTreeMap::new();
    let mut materials = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut read=db.prepare("SELECT r.id,r.data,p.pool FROM records r JOIN pools p ON p.base=r.id WHERE r.kind='base' AND r.name=?1 AND json_extract(r.data,'$.item_class')=?2 AND json_extract(r.data,'$.release_state')='released' ORDER BY r.id")?;
    let mut modifier=db.prepare("SELECT a.kind,a.family,a.id,a.level,a.tier,r.name,r.data FROM affixes a JOIN records r ON r.kind='modifier' AND a.id=r.id WHERE a.pool=?1 ORDER BY a.kind,a.family,a.level DESC,a.id")?;
    for base in catalog::bases(&db)? {
        if !CLASSES.contains(&base.item_class.as_str()) {
            continue;
        }
        let mut rows = read.query([&base.name, &base.item_class])?;
        let Some(row) = rows.next()? else { continue };
        let id: String = row.get(0)?;
        let data: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let pool: u32 = row.get(2)?;
        if rows.next()?.is_some() || !seen.insert(base.name.clone()) {
            bases.remove(&base.name);
            continue;
        }
        let mut implicits = vec![];
        let mut implicit_ids = vec![];
        let mut hidden = vec![];
        for key in data["implicits"].as_array().into_iter().flatten() {
            let key = key.as_str().context("bad implicit")?;
            let m = catalog::by_id(&db, "modifier", key)?.context("implicit ID")?;
            let text = catalog::plain(m["text"].as_str().unwrap_or(""));
            if text.trim().is_empty() {
                hidden.push(json!({"id":key,"stats":m["stats"],"grants":m["grants_effects"]}));
            } else {
                implicit_ids.push(key);
                implicits.push(text);
            }
        }
        bases.insert(base.name,json!({"id":id,"class":base.item_class,"drop_level":base.drop_level,"pool":pool,"tags":data["tags"],"implicits":implicits,"implicit_ids":implicit_ids,"hidden":hidden,"properties":data["properties"],"requirements":data["requirements"]}));
        if pools.contains_key(&pool) {
            continue;
        }
        let mut rows = modifier.query([pool])?;
        let mut mods = vec![];
        let mut highest = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let family: String = row.get(1)?;
            let ascending: u32 = row.get(4)?;
            // Tier one is the strongest level in the full pool, before ilvl filtering.
            let tier = *highest
                .entry((kind.clone(), family.clone()))
                .or_insert(ascending)
                - ascending
                + 1;
            let info: Value = serde_json::from_str(&row.get::<_, String>(6)?)?;
            let effect = catalog::plain(info["text"].as_str().unwrap_or(""));
            mods.push(json!({"side":kind,"family":family,"id":row.get::<_,String>(2)?,"level":row.get::<_,u32>(3)?,
                "tier":tier,"name":row.get::<_,String>(5)?,"effect":effect,"groups":info["groups"]}));
        }
        pools.insert(pool, mods);
    }
    let mut read=db.prepare("SELECT id,name,data FROM records WHERE kind='base' AND json_extract(data,'$.release_state')='released' AND name!='' ORDER BY id")?;
    let mut rows = read.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let data: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let tags = serde_json::from_value::<Vec<String>>(data["tags"].clone()).unwrap_or_default();
        let kind = if data["item_class"] == "Omen" {
            "Omen"
        } else if tags.iter().any(|t| t == "essence") {
            "Essence"
        } else if tags.iter().any(|t| t == "catalyst") {
            "Catalyst"
        } else if tags.iter().any(|t| t == "rune") {
            "Rune"
        } else if id.contains("/SoulCores/") {
            "Augment"
        } else if id.contains("/Currency/") {
            "Currency"
        } else {
            continue;
        };
        let description = catalog::plain(data["properties"]["description"].as_str().unwrap_or(""));
        if kind == "Essence" {
            if let Some(record) = source
                .get::<Option<Table>>(id.as_str())
                .map_err(|e| anyhow::anyhow!("{e}"))?
            {
                let info: Value = lua
                    .from_value(mlua::Value::Table(record))
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                if info["name"] == name && info["mods"].is_object() {
                    essences.insert(name.clone(), info["mods"].clone());
                }
            }
        } else if matches!(kind, "Rune" | "Augment")
            && let Some(data) = catalog::by_id(&db, "augments", &id)?
        {
            let mut labels = BTreeMap::new();
            for (key, row) in data["categories"].as_object().into_iter().flatten() {
                let lines: Vec<String> = row["stat_text"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str())
                    .map(catalog::plain)
                    .collect();
                if !lines.is_empty() {
                    labels.insert(key, lines);
                }
            }
            augments.insert(name.clone(),json!({"effects":labels,"level":data["required_level"].as_u64().unwrap_or(1),"limit":data["limit"]}));
        }
        if !description.is_empty() {
            descriptions.insert(name.clone(), description);
        }
        materials.insert(id, json!([kind, name]));
    }
    ensure!(
        bases.len() > 100 && !pools.is_empty() && !materials.is_empty(),
        "Unexpected catalog"
    );
    let total: usize = pools.values().map(Vec::len).sum();
    println!(
        "{} matched Essence records from {}, {} augments, {} descriptions",
        essences.len(),
        essence_sha,
        augments.len(),
        descriptions.len()
    );
    let data = json!({"essence_sha":essence_sha,"essences":essences,"augments":augments,"descriptions":descriptions,"version":version,"source":serde_json::from_str::<Value>(&provenance)?["sha256"],
        "bases":bases,"pools":pools,"materials":materials});
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    serde_json::to_writer(&mut z, &data)?;
    z.flush()?;
    let compressed = z.finish()?;
    println!(
        "{} bases, {} pools, {} affix rows, {} materials, {} bytes, patch {}",
        bases.len(),
        pools.len(),
        total,
        materials.len(),
        compressed.len(),
        version
    );
    fs::write(output, compressed)?;
    Ok(())
}
