//! End-to-end signed pack gate. This executable is also its own child worker,
//! exercising the production framing, cancellation boundary and build services.
use anyhow::{Result, ensure};
use pob2_optimizer::{
    account::Member,
    build::{self, Layout},
    engine::{
        self,
        worker::{self, Worker},
    },
    item::hash,
    snapshots::{self, Selection},
    storage,
};
use serde_json::{Value, json};
use std::path::Path;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|x| x == "--engine-worker") {
        return worker::serve(Path::new(&args.next().unwrap()));
    }
    let Some(path) = std::env::var_os("POB2_TEST_PACK") else {
        println!(
            "calculator integration skipped. Set POB2_TEST_PACK to an authenticated dev pack."
        );
        return Ok(());
    };
    let mut worker = Worker::spawn(Path::new(&path))?;
    crafted_endpoints(&mut worker)?;
    character_classes(&mut worker)?;
    discovery(&mut worker)?;
    progression(&mut worker)?;
    sync(&mut worker, Path::new(&path))?;
    gear(&mut worker)?;
    analyze(&mut worker)?;
    gloves(&mut worker)?;
    socket_plans(&mut worker)?;
    crafting(&mut worker)?;
    println!(
        "Passed complete character import, same-level update, duplicate, invalid inputs, stale reply and Undo"
    );
    Ok(())
}
fn character_classes(worker: &mut Worker) -> Result<()> {
    let mut data: Value = serde_json::from_str(include_str!("../fixtures/character.json"))?;
    data["realm"] = json!("pc");
    data["passives"]["hashes"] = json!([]);
    for id in ["Monk1", "Shadow2", "Duelist1"] {
        data["class"] = json!(id);
        let member = Member::parse(&hash("test-account"), &data)?;
        let preview = snapshots::synthetic(&member, json!({"character":data}), None, worker)?;
        let doc = build::parse(&preview.body.xml)?;
        assert_eq!(
            build::attr(build::active_tree(&doc)?, "ascendancyInternalId"),
            Some(id)
        );
    }
    // A Master at Arms specialisation is a legal weapon-only ascendancy passive.
    let mut mastery = data.clone();
    mastery["class"] = json!("Duelist1");
    mastery["passives"]["specialisations"] = json!({"set1":[8478]});
    let duelist = Member::parse(&hash("test-account"), &mastery)?;
    let granted = snapshots::synthetic(&duelist, json!({"character":mastery}), None, worker)?;
    let doc = build::parse(&granted.body.xml)?;
    let set = build::active_tree(&doc)?.get_child("WeaponSet1").unwrap();
    assert_eq!(build::attr(set, "nodes"), Some("8478"));
    mastery["class"] = json!("Monk1");
    let other = Member::parse(&hash("test-account"), &mastery)?;
    assert!(snapshots::synthetic(&other, json!({"character":mastery}), None, worker).is_err());
    data["passives"]
        .as_object_mut()
        .unwrap()
        .remove("quest_stats");
    data["equipment"][0]
        .as_object_mut()
        .unwrap()
        .remove("frameType");
    data["equipment"][0]["frameTypeId"] = json!("Rare");
    for id in ["Mercenary", "Shadow"] {
        data["class"] = json!(id);
        let member = Member::parse(&hash("test-account"), &data)?;
        let preview = snapshots::synthetic(&member, json!({"character":data}), None, worker)?;
        assert!(preview.body.warnings.iter().any(|w| w.contains("quest")));
        assert_eq!(
            preview.body.totals.as_ref().unwrap().class.as_deref(),
            Some(id)
        );
    }
    // A weapon's default attack has no independent gem level. Only the
    // calculator knows which attacks this weapon pair actually grants.
    let member = Member::parse(&hash("test-account"), &data)?;
    data["equipment"][0] = json!({
        "inventoryId":"Weapon", "id":"a1".repeat(32), "ilvl":5, "identified":true,
        "frameTypeId":"Normal","name":"","baseType":"Wooden Club","typeLine":"Wooden Club"
    });
    data["skills"] = json!([{"typeLine":"Mace Strike"}]);
    let default = snapshots::synthetic(&member, json!({"character":data}), None, worker)?;
    let mut reported = data.clone();
    reported["skills"][0]["properties"] = json!([{"name":"Level","values":[["1",0]]}]);
    let calculated = snapshots::synthetic(&member, json!({"character":reported}), None, worker)?;
    assert!(
        calculated
            .body
            .warnings
            .iter()
            .any(|w| w.contains("default attack level"))
    );
    assert_eq!(
        Layout::from_xml(&calculated.body.xml)?
            .main_skill()
            .unwrap()
            .level,
        12
    );
    let mut swap = data.clone();
    swap["equipment"][0]["inventoryId"] = json!("Weapon2");
    let other = snapshots::synthetic(&member, json!({"character":swap}), None, worker)?;
    assert_eq!(Layout::from_xml(&other.body.xml)?.weapon_set, 2);
    assert_eq!(other.body.totals.as_ref().unwrap().weapon_set, 2);
    let doc = build::parse(&default.body.xml)?;
    let active = build::active(
        doc.get_child("Skills").unwrap(),
        "SkillSet",
        "activeSkillSet",
    )?;
    let attack = build::children(active, "Skill").next().unwrap();
    assert_eq!(build::attr(attack, "source"), Some("Default Attack"));
    assert_eq!(
        build::attr(attack.get_child("Gem").unwrap(), "nameSpec"),
        Some("Mace Strike")
    );
    data["skills"][0]["typeLine"] = json!("Spark");
    for extra in [None, Some(json!([{"values":[["One Hand Mace",0]]}]))] {
        if let Some(reqs) = extra {
            data["skills"][0]["weaponRequirements"] = reqs;
        }
        let error = snapshots::synthetic(&member, json!({"character":data}), None, worker)
            .expect_err("an ordinary spell needs a level");
        assert!(error.to_string().contains("level"), "{error}");
    }
    println!(
        "Passed internal ascendancy IDs, base classes, modern item frames, omitted quest stats and verified default attacks"
    );
    Ok(())
}
fn preview_revision(pack: &Path, preview: &snapshots::Preview) -> Result<()> {
    // A second window can switch calculators between preview and Save.
    let home = tempfile::tempdir()?;
    let home = home.path();
    let dir = home.join("engines");
    std::fs::create_dir(&dir)?;
    let id = preview
        .body
        .totals
        .as_ref()
        .unwrap()
        .provenance
        .as_ref()
        .unwrap()
        .engine_hash
        .clone();
    std::fs::copy(pack, dir.join(format!("{id}.pack")))?;
    let marker = dir.join("selection.json");
    let selected = serde_json::to_vec(&json!({"active":id,"previous":"baseline"}))?;
    let changed = hash("simulated independent selection");
    ensure!(changed != id);
    let other = serde_json::to_vec(&json!({"active":changed,"previous":id}))?;
    std::fs::write(&marker, &selected)?;
    let runtime = engine::Runtime::default();
    let result = runtime.run(home, |worker| {
        let v = worker.control()?;
        std::fs::write(&marker, &other)?;
        Ok(v)
    });
    ensure!(
        result
            .err()
            .is_some_and(|e| e.to_string().contains("Calculator changed")),
        "Stale measurements reached the client"
    );
    let ticket = Selection::default().ticket();
    let stale = snapshots::save_current(home, preview, None, &ticket, 1);
    ensure!(
        stale
            .err()
            .is_some_and(|e| e.to_string().contains("calculator changed"))
            && !storage::database(home).exists(),
        "A stale preview was saved"
    );
    std::fs::write(&marker, &selected)?;
    let saved = snapshots::save_current(home, preview, None, &ticket, 2)?;
    ensure!(saved.snapshot.revision == 1 && !saved.duplicate);
    println!("Passed engine changes during calculation and between preview and save");
    Ok(())
}
fn sync(worker: &mut Worker, pack: &Path) -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let selection = Selection::default();
    let mut data: Value = serde_json::from_str(include_str!("../fixtures/complete.json"))?;
    let member = Member::parse(&hash("test-account"), &data)?;
    let name = &member.name;
    let mut runed = data.clone();
    runed["equipment"].as_array_mut().unwrap().push(json!({
        "inventoryId":"Boots","frameTypeId":"Normal","name":"","id":"12".repeat(32),
        "identified":true,"ilvl":38,"baseType":"Rough Greaves","typeLine":"Rough Greaves",
        "sockets":[{"group":0,"type":"rune"}],
        "socketedItems":[{"baseType":"Desert Rune","typeLine":"Desert Rune"}],
        "runeMods":["+14% to Fire Resistance"]
    }));
    let with_rune = snapshots::synthetic(&member, json!({"character":runed}), None, worker)?;
    assert!(Layout::from_xml(&with_rune.body.xml)?.gear["Boots"].contains("Rune: Desert Rune"));
    let mut unlisted = runed.clone();
    unlisted["equipment"][3]
        .as_object_mut()
        .unwrap()
        .remove("sockets");
    let from_inserts = snapshots::synthetic(&member, json!({"character":unlisted}), None, worker)?;
    assert!(Layout::from_xml(&from_inserts.body.xml)?.gear["Boots"].contains("Rune: Desert Rune"));
    unlisted["equipment"][3]["sockets"] = json!([]);
    let empty = snapshots::synthetic(&member, json!({"character":unlisted}), None, worker)?;
    assert!(Layout::from_xml(&empty.body.xml)?.gear["Boots"].contains("Rune: Desert Rune"));
    unlisted["equipment"][3]["socketedItems"][0]["baseType"] = json!("Ruby");
    assert!(snapshots::synthetic(&member, json!({"character":unlisted}), None, worker).is_err());
    let mut doubled = runed.clone();
    let body = &mut doubled["equipment"][3];
    body["inventoryId"] = json!("BodyArmour");
    body["typeLine"] = json!("Fur Plate");
    body["baseType"] = json!("Fur Plate");
    body["socketedItems"]
        .as_array_mut()
        .unwrap()
        .push(json!({"baseType":"Desert Rune","typeLine":"Desert Rune"}));
    body["runeMods"] = json!(["+28% to Fire Resistance"]);
    let both = snapshots::synthetic(&member, json!({"character":doubled}), None, worker)?;
    assert_eq!(
        Layout::from_xml(&both.body.xml)?.gear["Body Armour"]
            .matches("Rune: Desert Rune")
            .count(),
        2
    );
    doubled["equipment"][3]["sockets"][0]["type"] = json!("jewel");
    assert!(snapshots::synthetic(&member, json!({"character":doubled}), None, worker).is_err());
    for socket in [json!(null), json!(1), json!(-1)] {
        runed["equipment"][3]["socketedItems"][0]["socket"] = socket;
        assert!(snapshots::synthetic(&member, json!({"character":runed}), None, worker).is_err());
    }
    let preview = snapshots::synthetic(&member, json!({"character":data}), None, worker)?;
    assert!(snapshots::list(&db, "Practice")?.is_empty());
    preview_revision(pack, &preview)?;
    assert_eq!(preview.summary()?.level, 47);
    assert!(preview.body.warnings.iter().any(|w| w.contains("Impale")));
    if let Some(dir) = std::env::var_os("POB2_PREVIEW_DIR") {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            Path::new(&dir).join("import-data.json"),
            serde_json::to_vec(&preview.body)?,
        )?;
    }
    let original = snapshots::commit(&mut db, &preview, None, &selection.ticket(), 100)?.snapshot;
    assert!(!original.undo);
    let initial = original.body.totals.as_ref().unwrap();
    assert_eq!(initial.weapon_set, 1);
    let passives = pob2_optimizer::profiles::passive_names(&db, &original)?;
    ensure!(
        !passives.is_empty(),
        "Missing active passive labels from the trusted pack"
    );
    assert_eq!(initial.skill, "Spark");
    ensure!(
        initial.stat("intelligence").is_some_and(|v| v >= 17.),
        "Two Intelligence allocations were skipped"
    );
    let doc = build::parse(&original.body.xml)?;
    let layout = Layout::read(&doc)?;
    assert_eq!(layout.main_skill().unwrap().supports, ["Rapid Casting I"]);
    assert_eq!(layout.main_skill().unwrap().level, 3);
    for marker in [
        "WeaponSet2",
        "Jewel 60735",
        "configBossFaceBroken",
        "MaligarosPerfectionPlayer",
        "Weapon 1 Swap",
    ] {
        ensure!(original.body.xml.contains(marker), "Missing {marker}")
    }
    let jewel = "Item Class: Jewels\nRarity: Rare\nTrial Eye\nRuby\n--------\nItem Level: 35\n--------\n+20 to Strength";
    let positions =
        pob2_optimizer::gear::positions(&pob2_optimizer::item::Item::parse(jewel)?, &layout);
    assert_eq!(positions, ["Jewel 60735"]);
    let swap = pob2_optimizer::gear::Scenario::single("alternative", "Jewel 60735", jewel);
    let alternative =
        pob2_optimizer::gear::evaluate(&original.body.xml, None, &[swap], Some(worker))?;
    let result = &alternative.rows[0];
    ensure!(
        result.excluded.is_none(),
        "Passive jewel failed {:?}",
        result.excluded
    );
    assert_eq!(result.delta["strength"], 10.);
    let higher = Member {
        level: 48,
        ..member.clone()
    };
    assert!(
        snapshots::synthetic(&higher, json!({"character":data}), Some(&original), worker).is_err()
    );
    let mut transfer = data.clone();
    transfer["league"] = json!("Permanent");
    assert!(
        snapshots::synthetic(
            &member,
            json!({"character":transfer}),
            Some(&original),
            worker
        )
        .is_err()
    );
    let wrong = Member {
        account: hash("another"),
        ..member.clone()
    };
    assert!(
        snapshots::synthetic(&wrong, json!({"character":data}), Some(&original), worker).is_err()
    );
    data["equipment"][0]["explicitMods"] = json!(["+60 to maximum Life"]);
    let update = snapshots::synthetic(&member, json!({"character":data}), Some(&original), worker)?;
    let stale = selection.ticket();
    selection.change();
    assert!(snapshots::commit(&mut db, &update, None, &stale, 190).is_err());
    assert_eq!(snapshots::require(&db, "Practice", name)?.synced, 100);
    let saved = snapshots::commit(&mut db, &update, None, &selection.ticket(), 200)?.snapshot;
    assert!(saved.undo);
    assert_eq!(
        saved.body.totals.as_ref().unwrap().stat("life"),
        initial.stat("life").map(|v| v + 30.)
    );
    assert!(snapshots::commit(&mut db, &update, None, &selection.ticket(), 205).is_err());
    let repeated = snapshots::synthetic(&member, json!({"character":data}), Some(&saved), worker)?;
    let duplicate = snapshots::commit(&mut db, &repeated, None, &selection.ticket(), 210)?;
    assert!(duplicate.duplicate && duplicate.snapshot.undo);
    assert_eq!(duplicate.snapshot.revision, saved.revision);
    for field in ["quest_stats", "properties"] {
        let mut bad = data.clone();
        let container = if field == "properties" {
            &mut bad["skills"][0]
        } else {
            &mut bad["passives"]
        };
        container.as_object_mut().unwrap().remove(field);
        assert!(
            snapshots::synthetic(&member, json!({"character":bad}), Some(&saved), worker).is_err()
        );
    }
    let mut detached = data.clone();
    detached["passives"]["hashes"]
        .as_array_mut()
        .unwrap()
        .push(json!(999999));
    let refused =
        snapshots::synthetic(&member, json!({"character":detached}), Some(&saved), worker)
            .expect_err("Never store a partial tree as a complete snapshot");
    let gap = refused.downcast_ref::<snapshots::TreeGap>().unwrap();
    assert_eq!(gap.missing, 1);
    assert!(!gap.items.is_empty() && !gap.skills.is_empty());
    assert!(!format!("{refused:?}").contains(&member.name));
    let mut invalid = data.clone();
    invalid["passives"]["specialisations"]["set2"] = json!([999999]);
    assert!(
        snapshots::synthetic(&member, json!({"character":invalid}), Some(&saved), worker).is_err()
    );
    assert!(
        snapshots::synthetic(
            &member,
            json!({"character":{"id":"invalid"}}),
            Some(&saved),
            worker
        )
        .is_err()
    );
    let current = snapshots::require(&db, "Practice", name)?;
    assert_eq!(current.body.xml, saved.body.xml);
    assert!(current.undo);
    assert_eq!(current.synced, 210);
    let restored = snapshots::undo(
        &mut db,
        "Practice",
        name,
        current.revision,
        &selection.ticket(),
    )?;
    assert_eq!(restored.body.xml, original.body.xml);
    assert_eq!(restored.synced, 100);
    assert!(!restored.undo);
    assert!(
        snapshots::undo(
            &mut db,
            "Practice",
            name,
            restored.revision,
            &selection.ticket()
        )
        .is_err()
    );
    let local = engine::DEMO.replace(
        r#"<Slot name="Boots" itemId="0"/>"#,
        r#"<Slot name="Boots" itemId="1"/>"#,
    );
    let mut previous = restored.clone();
    previous.body.xml=local.replace("Experiment","Équipement Ω")
        .replace("</Skills>",r#"<SkillSet id="2" title="Alternate"><Skill enabled="true" set1="true"><Gem enabled="true" level="1" nameSpec="Spark" gemId="Metadata/Items/Gems/SkillGemSpark" skillId="SparkPlayer" variantId="Spark"/></Skill></SkillSet></Skills>"#)
        .replace("</PathOfBuilding2>",r#"<Config><Input name="conditionMoving" boolean="true"/></Config></PathOfBuilding2>"#);
    let imported =
        snapshots::synthetic(&member, json!({"character":data}), Some(&previous), worker)?;
    assert!(
        imported.body.xml.contains("Équipement Ω")
            && imported.body.xml.contains("conditionMoving")
            && imported.body.xml.contains("Alternate")
    );
    let doc = build::parse(&imported.body.xml)?;
    assert!(
        build::slot_raw(&doc, "2", "Boots")
            .unwrap()
            .contains("Trial Step")
    );
    assert!(build::slot_raw(&doc, "1", "Boots").is_none());
    let mut empty = data.clone();
    empty["equipment"] = json!([]);
    empty["jewels"] = json!([]);
    empty["skills"] = json!([]);
    empty["passives"] = json!({"hashes":[50459],"specialisations":{},"jewel_data":{},"skill_overrides":{},"quest_stats":[]});
    let cleared =
        snapshots::synthetic(&member, json!({"character":empty}), Some(&restored), worker)?;
    let cleared_layout = Layout::from_xml(&cleared.body.xml)?;
    assert!(cleared_layout.gear.is_empty());
    assert!(
        !cleared
            .body
            .xml
            .contains("configBossFaceBroken\" number=\"2")
    );
    assert!(!cleared.body.xml.contains("Maligaro") && !cleared.body.xml.contains("Rapid Casting"));
    let p = snapshots::local("Practice", "Planned", None, &local, Some(worker))?;
    ensure!(
        build::slot_raw(&build::parse(&p.body.xml)?, "2", "Boots")
            .is_some_and(|s| s.contains("Trial Step")),
        "Missing alternate set"
    );
    Ok(())
}

fn gear(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::{
        gear::{self, Scenario},
        item::Item,
        loot,
    };
    let cur = engine::DEMO
        .replace("level=\"1\" main", "level=\"75\" main")
        .replace("AutoMode=\"true\"", "AutoMode=\"false\"")
        .replace("Rarity: RARE\nTrial Step", "Rarity: UNIQUE\nTrial Step")
        .replace(
            "+14 to maximum Life",
            "+14 to maximum Life\n10% increased Movement Speed\n{rune}+7 to maximum Life",
        )
        .replace(
            "+15 to maximum Life",
            "+15 to maximum Life\n{rune}+9 to maximum Life",
        );
    let ring = "Item Class: Rings\nRarity: Rare\nTrial Loop\nIron Ring\n--------\nItem Level: 35\n--------\n+22 to maximum Life";
    let boots = "Rarity: RARE\nTrial Speed\nRough Greaves\nItem Level: 35\nImplicits: 0\n30% increased Movement Speed\n+34 to maximum Life\n{rune}+18 to maximum Life";
    let invalid = "Rarity: RARE\nNo Strength\nRough Greaves\nRequires: Level 80, 999 Str\nItem Level: 75\nImplicits: 0\n+10 to maximum Life";
    let mut scenarios = vec![
        Scenario::single("boots", "Boots", boots),
        Scenario::single("impossible", "Boots", invalid),
    ];
    let current = Layout::from_xml(&cur)?;
    let positions = gear::positions(&Item::parse(ring)?, &current);
    assert_eq!(positions, ["Ring 1", "Ring 2"]);
    for position in &positions {
        scenarios.push(Scenario::single(position, position, ring))
    }
    let batch = gear::evaluate(&cur, Some("Blade of Night"), &scenarios, Some(worker))?;
    let actual = batch.actual.unwrap();
    let boots = &batch.rows[0];
    ensure!(
        boots.usable(),
        "Invalid boots {:?} {:?}",
        boots.unmet,
        boots.excluded
    );
    let base = boots.before.as_ref().unwrap();
    let after = boots.after.as_ref().unwrap();
    let planned = boots.planned.as_ref().unwrap();
    assert_eq!(
        actual.stat("life").unwrap() - base.stat("life").unwrap(),
        7.
    );
    assert_eq!(
        after.stat("life").unwrap() - base.stat("life").unwrap(),
        20.
    );
    assert_eq!(
        planned.stat("life").unwrap() - after.stat("life").unwrap(),
        18.
    );
    assert!(boots.delta["speed"] > 19.9);
    assert!(boots.lost.iter().any(|s| s.contains("Trial Step")));
    assert_eq!(boots.assessment(), "Faster");
    assert!(
        batch.rows[1]
            .unmet
            .iter()
            .any(|s| s.contains("999 strength"))
    );
    assert!(batch.rows[1].unmet.iter().any(|s| s.contains("80 level")));
    for row in &batch.rows[2..] {
        assert_eq!(row.delta["life"], 22.);
        assert!(row.usable() && row.comparable_dps);
    }
    let missing = gear::evaluate(&cur, Some("Missing skill"), &scenarios[2..3], Some(worker))?;
    assert!(!missing.rows[0].comparable_dps && !missing.rows[0].delta.contains_key("dps"));
    let other = actual.clone();
    let mut changed = actual.clone();
    changed.weapon_set += 1;
    assert!(!gear::same_skill(&other, &changed));
    let before = worker.calculate(vec![cur.clone()])?;
    assert!(actual.equivalent(&before[0]));
    let home = tempfile::tempdir()?;
    let run = loot::run(
        home.path(),
        &loot::Options {
            league: Some("Practice".to_owned()),
            offline: true,
            record: true,
            ..Default::default()
        },
        loot::Source::Supplied(ring.into()),
        &mut pob2_optimizer::input::WindowsHistory,
        100,
    )?;
    let preview = snapshots::local("Practice", "Offline", None, &cur, None)?;
    let mut db = storage::open(home.path(), true)?;
    let s =
        snapshots::commit(&mut db, &preview, None, &Selection::default().ticket(), 101)?.snapshot;
    let profile = pob2_optimizer::profiles::profile(&db, &s)?;
    let metrics = pob2_optimizer::character_loot::metrics(&profile, &missing.rows[0])?;
    assert!(metrics.dps_pct.is_none() && metrics.dps_delta.is_none());
    assert!(metrics.provenance.is_some());
    let glove =
        include_str!("../fixtures/progression-gloves.txt").replace("+12 to Intelligence", "");
    let original_glove = format!("{glove}\n+25 to Intelligence");
    let before_boot =
        current.gear["Boots"].replace("Item Level:", "Requires: Level 1, 25 Int\nItem Level:");
    assert!(before_boot.contains("25 Int"));
    let source = build::variant(
        &cur,
        &[
            ("Boots".into(), Some(before_boot)),
            ("Gloves".into(), Some(original_glove)),
        ]
        .into(),
        None,
        None,
    )?;
    let replacement = format!("{glove}\n+90 to maximum Life\n{{rune}}+25 to Intelligence");
    let batch = gear::evaluate(
        &source,
        None,
        &[Scenario::single("swap", "Gloves", &replacement)],
        Some(worker),
    )?;
    let failed = &batch.rows[0];
    ensure!(
        failed
            .unmet
            .iter()
            .any(|t| t.contains("Boots") && t.contains("intelligence")),
        "Missing attribute check. {:?} {:?} {:?}",
        failed.unmet,
        failed.excluded,
        failed.after.as_ref().and_then(|v| v.stat("intelligence"))
    );
    assert!(!failed.usable() && !failed.comparable_dps);
    assert!(failed.planned_unmet.is_empty());
    let compared = gear::compare(&s, &run, None, Some(worker))?;
    assert_eq!(compared.ids, [1]);
    assert_eq!(compared.batch.rows.len(), 2);
    assert!(compared.table(101).markdown().contains("Ring 2"));
    assert!(compared.table(101).markdown().contains("cold cap"));
    if let Some(dir) = std::env::var_os("POB2_PREVIEW_DIR") {
        let mut sample = s.clone();
        sample.name = "Sample".into();
        let data = serde_json::to_string(&[
            ring,
            "Rarity: RARE\nTrial Speed\nRough Greaves\nItem Level: 35\nImplicits: 0\n30% increased Movement Speed\n+34 to maximum Life",
            invalid,
        ])?;
        let run = loot::run(
            home.path(),
            &loot::Options {
                league: Some("Practice".to_owned()),
                offline: true,
                record: true,
                ..Default::default()
            },
            loot::Source::Supplied(data),
            &mut pob2_optimizer::input::WindowsHistory,
            101,
        )?;
        let result = gear::compare(&sample, &run, None, Some(worker))?;
        std::fs::write(
            Path::new(&dir).join("upgrade-data.json"),
            serde_json::to_vec(&result.table(101))?,
        )?;
    }
    println!(
        "Passed both ring slots, boots +20% movement, lost unique, level and strength, disabled damage comparison, actual and socket-free swaps"
    );
    Ok(())
}

fn analyze(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::{
        analysis::{self, Options},
        runes::Book,
    };
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let p = snapshots::local("Practice", "Sample", None, engine::DEMO, None)?;
    let s = snapshots::commit(
        &mut db,
        &p,
        None,
        &snapshots::Selection::default().ticket(),
        100,
    )?
    .snapshot;
    let before = std::fs::read(storage::database(temp.path()))?;
    let opts = Options {
        skill: Some("Blade of Night".into()),
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let result = analysis::inspect(&db, &s, &Book::offline(), &opts, Some(worker), 101)?;
    let tests = result["sensitivity"]["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("No measured tests. {:?}", result["warnings"]));
    assert_eq!(tests.len(), 14, "{}", result["warnings"]);
    assert_eq!(result["equipped"]["life"], 71.);
    assert_eq!(
        tests.iter().find(|r| r["stat"] == "life").unwrap()["delta"]["life"],
        50.
    );
    assert!(
        tests
            .iter()
            .all(|r| r["dps_pct"].is_number() && r["modifier"].is_string())
    );
    assert!(result["sensitivity"]["best_dps_gain"].is_string());
    println!(
        "Passed 14 isolated probes in {:.1} ms. Strongest DPS response {}",
        start.elapsed().as_secs_f64() * 1000.,
        result["sensitivity"]["best_dps_gain"]
    );
    let bad = Options {
        skill: Some("Not enabled".into()),
        ..opts
    };
    let fallback = analysis::inspect(&db, &s, &Book::offline(), &bad, Some(worker), 102)?;
    assert_eq!(fallback["mode"], "estimates");
    assert!(fallback["sensitivity"].is_null() && fallback["equipped"].is_null());
    assert_eq!(before, std::fs::read(storage::database(temp.path()))?);
    Ok(())
}

fn gloves(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::{
        optimizer::{Options, Request},
        plans::Plan,
        runes::Book,
        stash,
    };
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let xml = build::variant(engine::DEMO, &Default::default(), None, Some(65))?;
    let p = snapshots::local("Practice", "Sample", None, &xml, None)?;
    let s = snapshots::commit(&mut db, &p, None, &Selection::default().ticket(), 100)?.snapshot;
    stash::correct(
        &mut db,
        "Practice",
        "Currency",
        &stash::counts(&["ex=40".into()])?,
        100,
    )?;
    let header = "Rarity: Rare\nTrial Grip\nStocky Mitts\nItem Level: 40\nImplicits: 0\n";
    let mut mods = vec![
        "+50 to Strength".to_owned(),
        "Requires: Level 1, 999 Int\n+16 to maximum Life".to_owned(),
    ];
    mods.extend((17..=31).map(|n| format!("+{n} to maximum Life")));
    let listings=mods.into_iter().enumerate().map(|(i,m)|json!({"id":(i+1).to_string(),"slots":["Gloves"],"item":format!("{header}{m}"),"price":{"ex":i+1}})).collect::<Vec<_>>();
    let plan = Plan::import(
        json!({"league":"Practice","slots":["Gloves"],"budget":{"unit":"ex","balances":"stash","convert":false},"listings":listings}),
        &s,
        101,
    )?;
    let before = std::fs::read(storage::database(temp.path()))?;
    let opt = Options {
        skill: Some("Blade of Night".into()),
        exhaustive: true,
        ..Default::default()
    };
    let req = Request {
        db: &db,
        s: &s,
        plan: &plan,
        book: &Book::offline(),
        options: &opt,
        at: 101,
    };
    let guess = req.run(None)?;
    assert_ne!(
        guess["recommendations"]["best_overall"]["swaps"]["Gloves"],
        "1"
    );
    let start = std::time::Instant::now();
    let report = req.run(Some(worker))?;
    assert_eq!(
        report["coverage"]["attempted"], 17,
        "{}",
        report["coverage"]
    );
    assert_eq!(report["simulated"], 16, "{}", report["errors"]);
    assert_eq!(report["errors"][0]["error_kind"], "requirement");
    assert_eq!(report["coverage"]["mode"], "exhaustive");
    assert_eq!(report["coverage"]["complete"], false);
    let winner = &report["recommendations"]["best_overall"];
    assert_eq!(
        winner["swaps"],
        json!({"Gloves":"1"}),
        "{}",
        report["comparisons"]
    );
    assert!(winner["estimated_score"].as_f64().unwrap() < 0.);
    assert_eq!(winner["simulation"]["delta"]["life"], 85.);
    assert_eq!(winner["fit"]["dps_delta"], 0.);
    assert_eq!(report["grades"]["1"]["type"], "gloves");
    println!(
        "Passed exhaustive 17/17 offers in {:.1} ms. 16 successful, 999 Intelligence excluded. Preliminary {} to {} points, measured +85 life.",
        start.elapsed().as_secs_f64() * 1000.,
        winner["estimated_score"],
        winner["score"]
    );
    let limited = Options {
        exhaustive: false,
        simulation_limit: 2,
        ..opt.clone()
    };
    let bounded = Request {
        options: &limited,
        ..req
    }
    .run(Some(worker))?;
    assert_eq!(bounded["coverage"]["mode"], "bounded");
    assert_eq!(bounded["coverage"]["attempted"], 2);
    assert_eq!(bounded["coverage"]["omitted"], 15);
    assert_eq!(before, std::fs::read(storage::database(temp.path()))?);
    assert_eq!(s.body.xml, xml);
    Ok(())
}

fn socket_plans(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::{
        optimizer::{Options, Request, Sockets},
        plans::Plan,
        runes::Book,
        stash,
    };
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let armour = [
        ("Gloves", "Stocky Mitts", "Grip", "+120% to Fire Resistance"),
        ("Boots", "Rough Greaves", "Step", "+124% to Cold Resistance"),
        (
            "Body Armour",
            "Rusted Cuirass",
            "Vest",
            "+125% to Lightning Resistance",
        ),
    ];
    let changes=armour.map(|(slot,base,name,effect)|(slot.into(),Some(format!(
        "Rarity: Rare\n{name}\n{base}\nItem Level: 65\nSockets: S\nImplicits: 0\n{effect}")))).into();
    let xml = build::variant(engine::DEMO, &changes, None, Some(65))?;
    let p = snapshots::local("Practice", "Sample", None, &xml, None)?;
    let s = snapshots::commit(&mut db, &p, None, &Selection::default().ticket(), 100)?.snapshot;
    let plan = Plan::owned(&s, armour.map(|r| r.0.to_owned()).to_vec())?;
    let before = std::fs::read(storage::database(temp.path()))?;
    let sockets = Sockets {
        stock: stash::counts(&[
            "desert-rune=1".into(),
            "lesser-glacial-rune=1".into(),
            "lesser-storm-rune=1".into(),
        ])?,
        minimum: ["fire", "cold", "lightning"]
            .map(|k| (k.into(), 75.))
            .into(),
        ..Default::default()
    };
    let options = Options {
        skill: Some("Blade of Night".into()),
        exhaustive: true,
        sockets: Some(sockets),
        ..Default::default()
    };
    let req = Request {
        db: &db,
        s: &s,
        plan: &plan,
        book: &Book::offline(),
        options: &options,
        at: 101,
    };
    let start = std::time::Instant::now();
    let report = req.run(Some(worker))?;
    let near = &report["nearest_shortfall"];
    assert_eq!(
        report["equipped"]["totals"]["fire"], 60.,
        "{}",
        report["equipped"]
    );
    assert!(report["recommendations"]["best_overall"].is_null());
    assert_eq!(near["verified"], true, "{}", report["errors"]);
    assert_eq!(
        near["deficits"],
        json!({"cold":1.0,"fire":1.0}),
        "{} {} {}",
        near["final"],
        report["errors"],
        report["coverage"]
    );
    assert_eq!(near["final"]["totals"]["lightning"], 75.);
    assert_eq!(near["base"]["delta"], json!({}));
    assert_eq!(near["swaps"], json!({}));
    assert_eq!(near["resources"]["purchases"], json!({}));
    assert_eq!(before, std::fs::read(storage::database(temp.path()))?);
    println!(
        "Passed 3-stack final socket optimization in {:.1} ms. 74/74/75, two deficits of 1, {} alternatives",
        start.elapsed().as_secs_f64() * 1000.,
        report["coverage"]["attempted"]
    );
    Ok(())
}

#[path = "common/craft.rs"]
mod craft_fixture;
fn crafting(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::{
        catalog,
        craft::{Essence, Options, Request},
    };
    let h = tempfile::tempdir()?;
    let (db, s) = craft_fixture::setup(h.path())?;
    let index = catalog::require(h.path())?;
    let original = std::fs::read(storage::database(h.path()))?;
    let start = std::time::Instant::now();
    for (name, essence, key, low, high) in [
        ("boots.txt", None, "lightning", 10., 20.),
        ("magic.txt", Some(Essence::Body), "life", 80., 99.),
    ] {
        let options = Options {
            item: Some(h.path().join(name)),
            essence,
            ..Default::default()
        };
        let result = Request {
            db: &db,
            s: &s,
            catalog: Some(&index),
            options: &options,
            skill: Some("Blade of Night"),
            at: 101,
        }
        .run(Some(worker))?;
        let trial = &result["outcomes"][0];
        ensure!(
            result["mode"] == "PoB2"
                && trial["low"]["additional_delta"][key] == low
                && trial["high"]["additional_delta"][key] == high,
            "Check {key} craft. {} {} {} {} {}",
            result["warning"],
            result["crafting"],
            trial["low"]["error"],
            trial["low"]["additional_delta"],
            trial["high"]["additional_delta"]
        );
        ensure!(
            result["decision"] == "try_once",
            "Check decision {} {} {} {}",
            result["decision"],
            result["guidance"],
            trial["low"]["fit"],
            trial["low"]["additional_fit"]
        );
        assert!(result["odds"]["probability"].is_null());
        assert!(trial["low"]["fit"]["provenance"]["before"]["bridge"].is_number());
        if key == "lightning" {
            let other = Request {
                db: &db,
                s: &s,
                catalog: Some(&index),
                options: &options,
                skill: Some("Missing skill"),
                at: 101,
            }
            .run(Some(worker))?;
            assert_ne!(other["decision"], "try_once");
            let low = &other["outcomes"][0]["low"];
            assert!(
                low["fit"]["dps_delta"].is_null() && low["additional_fit"]["dps_pct"].is_null()
            );
            assert!(low["additional_delta"].get("dps").is_none());
        }
    }
    assert_eq!(original, std::fs::read(storage::database(h.path()))?);
    println!(
        "Passed both endpoints of Exalted and Essence trials in {:.1} ms, +10/20 lightning and +80/99 life incremental.",
        start.elapsed().as_secs_f64() * 1000.
    );
    Ok(())
}

fn discovery(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::engine::progression::Discovery;
    let xml = build::variant(
        engine::DEMO,
        &Default::default(),
        Some("Blade of Night"),
        Some(65),
    )?;
    let read = worker
        .progress(
            vec![xml],
            Some(Discovery {
                radius: 3,
                nodes: vec![1140],
            }),
        )?
        .remove(0);
    let p = &read.progress;
    ensure!(
        p.paths.contains_key("1140")
            && p.supports.contains_key("Rapid Attacks I")
            && p.levels.contains_key("3"),
        "Missing selected passive, support or gem level. Paths {} supports {} levels {}",
        p.paths.len(),
        p.supports.len(),
        p.levels.len()
    );
    println!(
        "Passed discovery. {} paths, {} supports, group {}, gem {:?}, levels {}, path {:?}, level 3 requires {:?}",
        p.paths.len(),
        p.supports.len(),
        p.group,
        p.gem_level,
        p.levels.len(),
        p.paths["1140"].route,
        p.levels["3"]
    );
    Ok(())
}

#[path = "common/progression.rs"]
mod progress_fixture;
fn progression(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::progression::Request;
    let h = tempfile::tempdir()?;
    let (db, s, plan, options) = progress_fixture::setup(h.path())?;
    let before = std::fs::read(storage::database(h.path()))?;
    let start = std::time::Instant::now();
    let result = Request {
        db: &db,
        s: &s,
        plan: &plan,
        options: &options,
        at: storage::now(),
    }
    .run(Some(worker))?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let actions = result["actions"].as_array().unwrap();
    let order = actions
        .iter()
        .map(|r| format!("{} {}", r["at_level"], r["name"]))
        .collect::<Vec<_>>();
    println!(
        "Progress 65-75 took {elapsed:.1} ms for {} builds. {order:?}. {}",
        result["coverage"]["builds"], result["warnings"]
    );
    ensure!(
        actions.len() == 5,
        "{} {}",
        result["excluded"],
        result["suggestions"]
    );
    let index = |kind: &str| actions.iter().position(|v| v["kind"] == kind).unwrap();
    let gem = index("gem");
    let gloves = actions
        .iter()
        .position(|v| v["name"] == "Trial Guard")
        .unwrap();
    let pass = &actions[index("passive")];
    let support = &actions[index("support")];
    let boot = actions.iter().find(|r| r["name"] == "Delta Step").unwrap();
    assert!(
        actions
            .windows(2)
            .all(|p| p[0]["at_level"].as_i64() <= p[1]["at_level"].as_i64())
    );
    assert!(gem > gloves);
    assert_eq!(actions[gloves]["expected_gains"]["life"], 25.);
    assert_eq!(actions[gem]["requires"]["intelligence"], 9.);
    assert_eq!(actions[gem]["requires"]["gem_level"], 3);
    assert!(actions[gem]["expected_gains"]["dps"].as_f64() > Some(0.));
    assert!(support["expected_gains"]["dps"].as_f64() > Some(0.));
    assert_eq!(support["requires"]["tier"], 1);
    assert_eq!(pass["at_level"], 67);
    assert_eq!(pass["requires"]["root"], 50459);
    assert_eq!(pass["requires"]["path"][0]["id"], 13828);
    assert_eq!(pass["requires"]["path"][1]["id"], 1140);
    assert_eq!(pass["expected_gains"]["intelligence"], 5.);
    assert_eq!(boot["at_level"], 70);
    assert_eq!(boot["expected_gains"]["life"], 66.);
    assert_eq!(boot["trade_link"]["availability_verified"], false);
    assert_eq!(result["points"]["used"], 2);
    assert_eq!(result["points"]["left"], 8);
    assert_eq!(result["budget"]["spent"], "5");
    assert_eq!(result["budget"]["remaining"], "0");
    assert_eq!(result["final"]["level"], 75);
    assert_eq!(result["final"]["intelligence"], 24.);
    assert_eq!(result["action_gain"]["life"], 91.);
    assert!(result["coverage"]["independent_controls"].as_u64() >= Some(3));
    let mut conflict = s.clone();
    conflict.level_report = Some(snapshots::edits::Level {
        level: 66,
        reported: 1,
        confirmed: None,
        conflict: true,
    });
    let guarded = Request {
        db: &db,
        s: &conflict,
        plan: &plan,
        options: &options,
        at: storage::now(),
    }
    .run(Some(worker))?;
    assert_eq!(
        guarded["level_conflict"],
        json!({"reported":66,"imported":1})
    );
    assert_eq!(guarded["actions"], json!([]));
    assert_eq!(guarded["budget"]["spent"], 0);
    assert!((result["action_gain"]["speed"].as_f64().unwrap() - 25.).abs() < 1e-6);
    assert_eq!(before, std::fs::read(storage::database(h.path()))?);
    ensure!(
        !result.to_string().contains("PathOfBuilding2") && !result.to_string().contains("Rarity:"),
        "Raw input exposed"
    );
    println!(
        "Passed support, gloves, gem, two-node path and boots. +91 life, +25% speed beyond leveling, 5 Ex spent, 3 Ex reserved. Mana gap {}",
        actions[gem]["mana_above_regen_per_second"]
    );
    Ok(())
}

fn crafted_endpoints(worker: &mut Worker) -> Result<()> {
    use pob2_optimizer::craft::planner as p;
    let home = tempfile::tempdir()?;
    let cancel = p::Cancel::default();
    let xml = engine::DEMO
        .replace("level=\"1\" main", "level=\"75\" main")
        .replace("AutoMode=\"true\"", "AutoMode=\"false\"");
    let start = std::time::Instant::now();
    for key in ["boots", "sword82"] {
        let input = p::read_item(p::example(key))?;
        let req = p::Request {
            goals: p::Goals::for_example(key),
            strategy: p::Strategy {
                risk: key == "sword82",
                ..Default::default()
            },
            ..Default::default()
        };
        let report = p::analyze(home.path(), "Practice", &input, &req, &cancel)?;
        let fingerprint = report.item.fingerprint();
        let demo = if key == "boots" {
            xml.clone()
        } else {
            xml.replace(
                "+14 to maximum Life",
                "+14 to maximum Life\n+200 to Strength\n+200 to Dexterity",
            )
        };
        let comparison = report.compare_copy(&demo, Some("Blade of Night"), 0, worker, &cancel)?;
        ensure!(!comparison.rows.is_empty(), "No compared equipment");
        for row in &comparison.rows {
            println!(
                "Crafted {key} {} {} · blocked {:?} · socket-free {:?} · additional {:?} · total {:?}",
                row.endpoint,
                row.slot,
                row.unavailable,
                row.socket_free.get("life"),
                row.socket_effect.get("fire"),
                row.equipped_to_finished.get("fire")
            );
        }
        ensure!(
            report.item.fingerprint() == fingerprint && report.progress.receipts.is_empty(),
            "Calculator touched the item or progress"
        );
        if key == "boots" {
            assert_eq!(comparison.basis, "Verified branch");
            assert_eq!(comparison.rows.len(), 2);
            for (row, life) in comparison.rows.iter().zip([66., 85.]) {
                ensure!(
                    row.unavailable.is_none(),
                    "Unexpected failure {:?}",
                    row.unavailable
                );
                assert_eq!(row.socket_free.get("life"), Some(&life));
                assert_eq!(row.socket_effect.get("fire_uncapped"), Some(&14.));
                assert_eq!(row.equipped_to_finished.get("fire_uncapped"), Some(&24.));
            }
        } else {
            assert!(comparison.basis.starts_with("Hypothetical"));
            assert!(
                comparison
                    .rows
                    .iter()
                    .any(|r| r.slot == "Weapon 1" && r.unavailable.is_none())
            );
            assert_eq!(report.proof.status, p::Status::NoProof);
            let low = report.compare_copy(engine::DEMO, None, 0, worker, &cancel)?;
            assert!(
                low.rows
                    .iter()
                    .all(|r| r.unavailable.is_some() && r.equipped_to_finished.is_empty())
            );
        }
    }
    println!(
        "Passed crafting endpoints, separated sockets and hypothetical sword in {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    Ok(())
}
