//! Synthetic storage, selection and local-only fallback tests. Measured cases
//! live in calculator.rs and require the actual signed calculator.
use anyhow::Result;
use clap::Parser;
use pob2_optimizer::{
    build::{self, Changes},
    cli::Cli,
    engine::{DEMO, Stats},
    gear::{self, Scenario},
    snapshots::{self, Selection},
    storage,
};
use std::collections::BTreeMap;

#[test]
fn same_name_cross_league_manual_conflict_revision_and_undo() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let selection = Selection::default();
    let ticket = selection.ticket();
    for league in ["A", "B"] {
        let proposal = snapshots::local(league, "Twin", None, DEMO, None)?;
        snapshots::commit(&mut db, &proposal, None, &ticket, 1)?;
    }
    let one = snapshots::require(&db, "A", "Twin")?;
    let pending = snapshots::local("A", "Twin", Some(&one), &DEMO.replace("+14", "+52"), None)?;
    let text = "Rarity: RARE\nReported Step\nRough Greaves\nItem Level: 35\n+15 to maximum Life";
    let edited = snapshots::report(&mut db, &one, "Boots", Some(Some(text)), 2)?;
    assert!(edited.current_xml()?.contains("Reported Step"));
    assert!(snapshots::commit(&mut db, &pending, None, &ticket, 3).is_err());
    let saved = snapshots::local(
        "A",
        "Twin",
        Some(&edited),
        &DEMO.replace("+14", "+52"),
        None,
    )?;
    selection.change();
    assert!(snapshots::commit(&mut db, &saved, None, &ticket, 4).is_err());
    let ticket = selection.ticket();
    let update = snapshots::commit(&mut db, &saved, None, &ticket, 5)?.snapshot;
    assert_eq!(update.conflicts, ["Boots"]);
    assert_eq!(update.manual["Boots"].as_deref(), Some(text));
    let same = snapshots::local("A", "Twin", Some(&update), &update.body.xml, None)?;
    let result = snapshots::commit(&mut db, &same, None, &ticket, 6)?;
    assert!(result.duplicate && result.snapshot.undo);
    let restored = snapshots::undo(&mut db, "A", "Twin", result.snapshot.revision, &ticket)?;
    assert_eq!(restored.synced, 1);
    assert!(restored.conflicts.is_empty());
    assert_eq!(restored.manual["Boots"].as_deref(), Some(text));
    assert_eq!(restored.body.xml, one.body.xml);
    let other = snapshots::require(&db, "B", "Twin")?;
    assert_eq!(other.revision, 1);
    assert!(other.manual.is_empty() && !other.undo);
    assert_eq!(snapshots::list(&db, "A")?.len(), 1);
    Ok(())
}
#[test]
fn aborted_transaction_preserves_undo_time_and_character() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let ticket = Selection::default().ticket();
    let p = snapshots::local("A", "Twin", None, DEMO, None)?;
    let original = snapshots::commit(&mut db, &p, None, &ticket, 10)?.snapshot;
    let p = snapshots::local(
        "A",
        "Twin",
        Some(&original),
        &DEMO.replace("+14", "+20"),
        None,
    )?;
    db.execute_batch("CREATE TRIGGER reject_update BEFORE UPDATE ON leagues BEGIN SELECT RAISE(ABORT,'interruption');END;")?;
    assert!(snapshots::commit(&mut db, &p, None, &ticket, 11).is_err());
    let after = snapshots::require(&db, "A", "Twin")?;
    assert_eq!(after.synced, 10);
    assert_eq!(after.revision, 1);
    assert!(!after.undo);
    assert_eq!(after.body.xml, DEMO);
    Ok(())
}
#[test]
fn requirements_caps_unknown_attribute_and_stats_only_are_explicit() -> Result<()> {
    let before = Stats {
        values: BTreeMap::from([("cold_uncapped".into(), 87.), ("cold".into(), 75.)]),
        ..Default::default()
    };
    let after = Stats {
        values: BTreeMap::from([("cold_max".into(), 75.), ("cold_uncapped".into(), 64.)]),
        ..Default::default()
    };
    let res = gear::resistance(&before, &after, "cold", 23.).unwrap();
    assert_eq!(
        (res.after, res.needed_to_cap, res.shortfall),
        (64., 11., 11.)
    );
    assert!(gear::resistance(&before, &after, "chaos", 5.).is_none());
    let text = "Rarity: RARE\nTrial Step\nRough Greaves\nItem Level: 35\nImplicits: 0\n30% increased Movement Speed";
    let result = gear::evaluate(
        DEMO,
        None,
        &[Scenario::single("Boots", "Boots", text)],
        None,
    )?;
    assert!(result.actual.is_none() && !result.rows[0].comparable_dps);
    assert_eq!(result.rows[0].assessment(), "Stats only");
    assert_eq!(result.rows[0].added["speed"], 30.);
    assert_eq!(result.rows[0].added["life"], -14.);
    assert!(build::variant(DEMO, &Changes::new(), Some("missing"), None).is_err());
    Ok(())
}
#[test]
fn preview_receipt_is_bound_to_input_character_and_revision() -> Result<()> {
    let home = tempfile::tempdir()?;
    let xml = home.path().join("offline.xml");
    std::fs::write(&xml, DEMO)?;
    let root = home.path().join("clean");
    let run = |extra: &[&str]| {
        let mut args = vec![
            "pob2-optimizer",
            "--home",
            root.to_str().unwrap(),
            "build-sync",
            "Name",
            "--league",
            "A",
            "--estimates",
            "--file",
            xml.to_str().unwrap(),
        ];
        args.extend(extra);
        Cli::try_parse_from(args)?.execute()
    };
    let p: serde_json::Value = serde_json::from_str(&run(&[])?)?;
    assert!(!root.exists());
    let apply = &["--apply", p["receipt"].as_str().unwrap()];
    std::fs::write(&xml, DEMO.replace("+14", "+30"))?;
    assert!(run(apply).is_err());
    assert!(!root.exists());
    std::fs::write(&xml, DEMO)?;
    assert!(run(apply)?.contains("updated"));
    assert!(run(apply).is_err());
    Ok(())
}

#[test]
fn read_only_v1_home_projects_new_schema_without_changing_original() -> Result<()> {
    let home = tempfile::tempdir()?;
    let path = storage::database(home.path());
    std::fs::create_dir_all(path.parent().unwrap())?;
    {
        let v1 = rusqlite::Connection::open(&path)?;
        v1.execute_batch(include_str!("../src/storage/schema.sql"))?;
        v1.pragma_update(None, "application_id", storage::APPLICATION_ID)?;
        v1.pragma_update(None, "user_version", 1)?;
        storage::touch(&v1, "Older", 1)?;
        v1.execute(
            "INSERT INTO drops(league,owner,fingerprint,name,base,rarity,raw,observed,details)
            VALUES('Older','','key','Trial Band','Iron Ring','Rare','sample',1,'{}')",
            [],
        )?;
    }
    let bytes = std::fs::read(&path)?;
    {
        let view = storage::open(home.path(), false)?;
        assert_eq!(storage::leagues(&view)?, ["Older"]);
        assert!(snapshots::list(&view, "Older")?.is_empty());
        assert_eq!(
            view.query_row("SELECT id FROM drops", [], |row| row.get::<_, i64>(0))?,
            1
        );
        assert!(storage::touch(&view, "Other", 2).is_err());
    }
    assert_eq!(std::fs::read(&path)?, bytes);
    let writer = storage::open(home.path(), true)?;
    assert!(writer.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))? >= 2);
    assert_eq!(
        writer.query_row("SELECT id FROM drops", [], |row| row.get::<_, i64>(0))?,
        1
    );
    Ok(())
}
#[test]
fn reordered_duplicate_skill_groups_retain_supports_or_withhold_dps() -> Result<()> {
    let old = build::Skill {
        group: 2,
        name: "Spark".into(),
        skill_id: "SparkPlayer".into(),
        level: 3,
        supports: vec!["Rapid Casting I".into()],
    };
    let other = build::Skill {
        group: 2,
        supports: vec![],
        ..old.clone()
    };
    let exact = build::Skill {
        group: 1,
        level: 4,
        ..old.clone()
    };
    let candidates = [other, exact.clone()];
    assert_eq!(
        old.resolve(&candidates).map(build::Skill::key),
        Some("#1".into())
    );
    assert!(
        old.resolve(&[
            old.clone(),
            build::Skill {
                group: 3,
                ..old.clone()
            }
        ])
        .is_none()
    );
    let before = DEMO.replace("Trial Step\nRough Greaves\nItem Level: 40", "unsupported");
    let row = gear::evaluate(
        &before,
        None,
        &[Scenario::single(
            "Boots",
            "Boots",
            "Rarity: RARE\nTrial Step\nRough Greaves\n+20 to maximum Life",
        )],
        None,
    )?
    .rows
    .remove(0);
    assert!(row.excluded.is_some() && row.added.is_empty());
    Ok(())
}
