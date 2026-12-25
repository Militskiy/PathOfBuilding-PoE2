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
    sync(&mut worker)?;
    gear(&mut worker)?;
    println!(
        "Passed complete character import, same-level update, duplicate, invalid inputs, stale reply and Undo"
    );
    Ok(())
}
fn sync(worker: &mut Worker) -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let selection = Selection::default();
    let mut data: Value = serde_json::from_str(include_str!("../fixtures/complete.json"))?;
    let member = Member::parse(&hash("test-account"), &data)?;
    let name = &member.name;
    let preview = snapshots::synthetic(&member, json!({"character":data}), None, worker)?;
    assert!(snapshots::list(&db, "Practice")?.is_empty());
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
