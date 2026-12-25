use anyhow::Result;
use clap::Parser;
use pob2_optimizer::{
    build::{self, Layout},
    cli::Cli,
    engine::DEMO,
    item::{self, Item},
    money, profiles,
    purchases::{self, Sale, Select},
    runes::{self, Book},
    snapshots::{self, Selection, Snapshot, edits},
    stash, storage,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::Path;
const L: &str = "Practice";
const N: &str = "Trainer";
const RING: &str = include_str!("../fixtures/ring.txt");
const BOOTS: &str = "Item Class: Boots\nRarity: Rare\nTrial Run\nRough Greaves\nItem Level: 35\nImplicits: 1\n+6 to maximum Life\n+25% to Cold Resistance";

fn saved(db: &mut Connection, xml: &str, at: i64) -> Result<Snapshot> {
    let old = snapshots::get(db, L, N)?;
    let p = snapshots::local(L, N, old.as_ref(), xml, None)?;
    Ok(snapshots::commit(db, &p, None, &Selection::default().ticket(), at)?.snapshot)
}
fn cli(path: &Path, args: &[&str]) -> Result<Value> {
    let cmd = Cli::try_parse_from(
        ["optimizer", "--home", path.to_str().unwrap()]
            .into_iter()
            .chain(args.iter().copied()),
    )?;
    Ok(serde_json::from_str(&cmd.execute()?)?)
}
#[test]
fn notes_are_partial_and_weights_override_enabled_evidence() -> Result<()> {
    let home = tempfile::tempdir()?;
    let p = home.path();
    std::fs::write(
        p.join("notes.json"),
        json!({"build":{"level":12},"skills":["Sword Mastery"],"items":{"Boots":"Unknown Step"}})
            .to_string(),
    )?;
    let notes = p.join("notes.json");
    let args = ["start", N, "--league", L, "--file", notes.to_str().unwrap()];
    assert_eq!(cli(p, &args)?["level"], 12);
    assert!(cli(p, &args).is_err());
    let report = cli(p, &["show", N, "--league", L, "--cached", "--raw"])?;
    assert_eq!(report["equipped"]["Boots"], "Unknown Step");
    assert_eq!(report["gear"], json!({}));
    assert_eq!(report["profile"]["weights"]["melee"], 10.);
    assert_eq!(report["freshness"]["stale"], true);
    std::fs::write(
        p.join("settings.json"),
        r#"{"weights":{"melee":0,"life":0.5},"minimums":{"life":500}}"#,
    )?;
    let profile = cli(
        p,
        &[
            "profile",
            N,
            "--league",
            L,
            "--file",
            p.join("settings.json").to_str().unwrap(),
        ],
    )?;
    assert_eq!(profile["weights"]["melee"], 0.);
    assert_eq!(profile["minimums"]["life"], 500.);
    assert!(cli(p, &["level", N, "--league", L, "--use-import"]).is_err());
    assert_eq!(cli(p, &["level", N, "--league", L, "35"])?["level"], 35);
    assert_eq!(
        cli(p, &["history", N, "--league", L])?
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(cli(p, &["level", N, "--league", L]).is_err());
    assert!(cli(p, &["level", N, "--league", L, "0"]).is_err());
    Ok(())
}
#[test]
fn confirmation_then_competing_save_and_moved_ring_never_duplicates() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let first = saved(&mut db, DEMO, 1)?;
    let manual = snapshots::report(&mut db, &first, "Ring 1", Some(Some(RING)), 2)?;
    let updated = edits::level(&mut db, &manual, Some(55), 3)?;
    assert_eq!(updated.synced, 1);
    let unchanged = edits::level(&mut db, &updated, Some(55), 4)?;
    assert_eq!(unchanged.revision, updated.revision);
    let matched = saved(&mut db, &updated.current_xml()?, 5)?;
    assert!(matched.manual.is_empty() && matched.reported["Ring 1"].confirmed.is_some());
    let moved = build::variant(
        DEMO,
        &[("Ring 2".into(), Some(RING.into()))].into(),
        None,
        Some(47),
    )?;
    let conflict = saved(&mut db, &moved, 6)?;
    assert_eq!(conflict.duplicate_slots["Ring 2"], "Ring 1");
    assert_eq!(conflict.conflicts, ["Ring 1"]);
    assert_eq!(
        profiles::show(&db, &conflict, false, 7)?["level_conflict"],
        json!({"imported":47,"reported":55})
    );
    let current = Layout::from_xml(&conflict.current_xml()?)?;
    assert_eq!(current.level, 55);
    assert!(current.slot("Ring 2").is_none() && current.slot("Ring 1").is_some());
    let restored = snapshots::report(&mut db, &conflict, "Ring 1", None, 8)?;
    let restored = edits::level(&mut db, &restored, None, 9)?;
    assert!(restored.manual.is_empty() && restored.duplicate_slots.is_empty());
    assert_eq!(restored.summary()?.level, 47);
    assert!(
        Layout::from_xml(&restored.current_xml()?)?
            .slot("Ring 2")
            .is_some()
    );
    assert_eq!(restored.body.xml, moved);
    Ok(())
}
#[test]
fn reports_stay_in_their_equipment_set_and_inactive_gems_do_not_guide_weights() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let first = saved(&mut db, DEMO, 1)?;
    let edited = snapshots::report(&mut db, &first, "Boots", Some(Some(BOOTS)), 2)?;
    assert_eq!(profiles::profile(&db, &edited)?.weights["melee"], 10.);
    let other = saved(
        &mut db,
        &DEMO
            .replace("activeItemSet=\"1\"", "activeItemSet=\"2\"")
            .replace("set1=\"true\"", "set1=\"false\""),
        3,
    )?;
    assert!(other.manual.is_empty() && other.reported.is_empty());
    assert!(
        !profiles::profile(&db, &other)?
            .weights
            .contains_key("melee")
    );
    let first = saved(&mut db, DEMO, 4)?;
    assert_eq!(first.manual["Boots"].as_deref(), Some(BOOTS));
    assert_eq!(first.body.xml, DEMO);
    Ok(())
}

#[test]
fn ordinary_socket_edits_are_reversible_and_never_add_a_named_effect_twice() -> Result<()> {
    let book = Book::offline();
    let boots = Item::parse(BOOTS)?;
    let change = |replace, add_socket| runes::Change {
        name: "Desert Rune",
        socket: None,
        replace,
        add_socket,
    };
    assert!(
        change(false, false)
            .render(&book, &boots, "boots", 30)
            .is_err()
    );
    assert!(
        change(false, true)
            .render(&book, &boots, "boots", 1)
            .is_err()
    );
    let (trial, _) = change(false, true).render(&book, &boots, "boots", 30)?;
    assert_eq!(item::without_sockets(&trial.raw), boots.raw);
    assert_eq!(book.rolls(&trial, "boots")["fire"], 14.);
    assert_eq!(book.rolls(&trial, "boots")["life"], 6.);
    assert_eq!(book.rolls(&trial, "boots")["cold"], 25.);
    let names_only = Item::parse(&trial.raw.replace(
        "Implicits: 2\n{enchant}{rune}+14% to Fire Resistance",
        "Implicits: 1",
    ))?;
    assert_eq!(book.rolls(&names_only, "boots")["fire"], 14.);
    let protected = runes::Change {
        name: "Storm Rune",
        ..change(false, false)
    };
    assert!(protected.render(&book, &trial, "boots", 30).is_err());
    let (second, details) = runes::Change {
        replace: true,
        ..protected
    }
    .render(&book, &trial, "boots", 30)?;
    assert_eq!(details["replaced"], "Desert Rune");
    assert_eq!(item::without_sockets(&second.raw), boots.raw);
    assert!(!book.rolls(&second, "boots").contains_key("fire"));
    assert_eq!(book.rolls(&second, "boots")["lightning"], 14.);
    for suffix in [
        "\nCorrupted",
        "\nMirrored",
        "\nSockets: X",
        "\nSockets: S\nRune: Master Rune",
        "\nSockets: S\n+14% to Fire Resistance (rune)",
    ] {
        assert!(
            change(true, true)
                .render(
                    &book,
                    &Item::parse(&format!("{BOOTS}{suffix}"))?,
                    "boots",
                    50
                )
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn one_receipt_survives_rune_versions_and_never_debits_confirmed_balances() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let xml = build::variant(DEMO, &Default::default(), None, Some(70))?;
    let s = saved(&mut db, &xml, 1)?;
    stash::correct(
        &mut db,
        L,
        "Currency",
        &stash::counts(&["ex=100".into(), "desert-rune=1".into()])?,
        1,
    )?;
    let balances = stash::wallet(&db, L, None, false)?.balances;
    let record = |db: &mut Connection, s: &Snapshot, slot, paid: &str| -> Result<Value> {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let result = purchases::record(
            &tx,
            s,
            Sale {
                label: "Boots",
                listing: "blue",
                raw: BOOTS,
                ask: &money::quoted(&["ex=12".into()])?,
                paid: &money::quoted(&[paid.into(), "chaos=2".into()])?,
                observed: Some(1),
                equip: slot,
            },
            2,
        )?;
        tx.commit()?;
        Ok(result)
    };
    assert!(record(&mut db, &s, Some("Gloves"), "ex=8").is_err());
    assert!(purchases::receipts(&db, &s, 2)?.is_empty());
    let receipt = record(&mut db, &s, Some("Boots"), "ex=8")?;
    assert_eq!(receipt["recorded"], true);
    let s = snapshots::require(&db, L, N)?;
    assert_eq!(
        record(&mut db, &s, Some("Boots"), "ex=8.0")?["recorded"],
        false
    );
    assert!(record(&mut db, &s, None, "ex=9").is_err());
    assert!(purchases::ledger(&mut db, &s, Some((1, false)), 3).is_err());
    let book = Book::offline();
    for (i, name) in ["Desert Rune", "Storm Rune"].into_iter().enumerate() {
        let s = snapshots::require(&db, L, N)?;
        purchases::rune(
            &mut db,
            &s,
            "Boots",
            runes::Change {
                name,
                socket: Some(1),
                replace: i > 0,
                add_socket: i == 0,
            },
            &book,
            4 + i as i64,
        )?;
    }
    let s = snapshots::require(&db, L, N)?;
    let receipt = &purchases::receipts(&db, &s, 7)?[0];
    assert_eq!(receipt.aliases.len(), 3);
    assert_eq!(receipt.paid["ex"], money::parse("8")?);
    assert_eq!(receipt.ask["ex"], money::parse("12")?);
    assert_eq!(receipt.slot.as_deref(), Some("Boots"));
    assert!(receipt.item.raw.contains("Storm Rune"));
    assert_eq!(purchases::obsolete(&db, &s)?.len(), 2);
    purchases::equip(&mut db, &s, Some("Boots"), Select::Empty, 8)?;
    let s = snapshots::require(&db, L, N)?;
    let ledger = purchases::ledger(&mut db, &s, Some((1, false)), 9)?;
    assert_eq!(ledger["total_paid"], json!({"ex":"8","chaos":"2"}));
    assert!(purchases::equip(&mut db, &s, None, Select::Purchase(1), 10).is_err());
    purchases::ledger(&mut db, &s, Some((1, true)), 11)?;
    purchases::equip(&mut db, &s, None, Select::Purchase(1), 12)?;
    let s = snapshots::require(&db, L, N)?;
    assert!(s.current_xml()?.contains("Storm Rune"));
    assert_eq!(s.body.xml, xml);
    assert_eq!(stash::wallet(&db, L, None, false)?.balances, balances);
    Ok(())
}
#[test]
fn local_catalog_keeps_weapon_and_armour_categories_separate() -> Result<()> {
    let Some(home) = std::env::var_os("POB2_TEST_CATALOG_HOME") else {
        return Ok(());
    };
    let book = Book::open(Path::new(&home))?;
    assert!(book.by_code.len() > 12);
    let r = book.get("Desert Rune")?;
    assert_eq!(r.lines("boots").unwrap(), ["+14% to Fire Resistance"]);
    assert_eq!(
        r.lines("one_hand_sword").unwrap(),
        ["Adds 7 to 11 Fire Damage"]
    );
    assert!(r.lines("ring").is_none());
    assert!(book.get("Unknown Rune").is_err());
    Ok(())
}

#[test]
fn additive_targets_use_the_full_equipped_item_without_double_counting() -> Result<()> {
    use pob2_optimizer::{analysis, trade};
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let xml=build::variant(DEMO,&[("Gloves".to_owned(),Some("Item Class: Gloves\nRarity: Rare\nTrial Grasp\nStocky Mitts\nRequires: Level 1, 23 Str\nSockets: S\nRune: Glacial Rune\nItem Level: 35\nImplicits: 1\n{enchant}{rune}+14% to Cold Resistance\n+23% to Cold Resistance".to_owned()))].into(),None,Some(35))?;
    let s = saved(&mut db, &xml, 1)?;
    let settings = serde_json::from_value(
        json!({"weights":{"attack_speed":4.0},"minimums":{"strength":50},"baseline":{"cold":87,"strength":30}}),
    )?;
    profiles::replace(&mut db, &s, &settings, 2)?;
    let s = snapshots::require(&db, L, N)?;
    let before = std::fs::read(storage::database(temp.path()))?;
    let opts = analysis::Options {
        slots: vec!["Gloves".into(), "Boots".into(), "Ring 2".into()],
        ..Default::default()
    };
    let result = analysis::inspect(&db, &s, &Book::offline(), &opts, None, 3)?;
    assert_eq!(result["mode"], "estimates");
    assert_eq!(result["profile_estimates"][0]["weighted_estimate"], 40.);
    assert_eq!(result["skipped"]["Ring 2"], "Empty");
    assert!(result["targets"]["fire"]["gap"].is_null());
    assert_eq!(result["targets"]["strength"]["gap"], 20.);
    let gloves = result["ranked_slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["slot"] == "Gloves")
        .unwrap();
    assert_eq!(gloves["replacement_needs"]["cold"]["without_slot"], 50.);
    assert_eq!(gloves["replacement_needs"]["cold"]["needed"], 25.);
    assert_eq!(gloves["preserve"]["cold"], 25.);
    for link in result["trade_links"].as_object().unwrap().values() {
        trade::buyout(link.as_str().unwrap(), L)?;
    }
    assert_eq!(before, std::fs::read(storage::database(temp.path()))?);
    Ok(())
}

#[test]
fn native_undo_restores_confirmations_but_does_not_replace_later_reports() -> Result<()> {
    for later in [None, Some(56), Some(42)] {
        let home = tempfile::tempdir()?;
        let mut db = storage::open(home.path(), true)?;
        let first = saved(
            &mut db,
            &build::variant(DEMO, &Default::default(), None, Some(50))?,
            1,
        )?;
        let manual = snapshots::report(&mut db, &first, "Ring 1", Some(Some(RING)), 2)?;
        let pending = edits::level(&mut db, &manual, Some(55), 3)?;
        let mut next = snapshots::local(L, N, Some(&pending), &pending.current_xml()?, None)?;
        next.body.origin = snapshots::Origin::Synthetic;
        let ticket = Selection::default().ticket();
        let mut confirmed = snapshots::commit(&mut db, &next, None, &ticket, 4)?.snapshot;
        assert!(confirmed.reported["Ring 1"].confirmed.is_some());
        assert!(confirmed.level_report.is_none());
        if let Some(level) = later {
            confirmed = edits::level(&mut db, &confirmed, Some(level), 5)?;
        }
        let restored = snapshots::undo(&mut db, L, N, confirmed.revision, &ticket)?;
        let level = restored.level_report.as_ref().unwrap();
        assert_eq!(level.level, later.unwrap_or(55));
        assert_eq!(level.reported, if later.is_some() { 5 } else { 3 });
        assert_eq!(level.conflict, later.is_some());
        assert!(restored.reported["Ring 1"].confirmed.is_none());
        assert!(restored.conflicts.is_empty());
    }
    Ok(())
}

#[test]
fn special_jewel_sockets_never_take_ordinary_martial_runes() -> Result<()> {
    let mut books = vec![Book::offline()];
    if let Some(home) = std::env::var_os("POB2_TEST_CATALOG_HOME") {
        books.push(Book::open(Path::new(&home))?)
    }
    for b in books {
        for base in [
            "Twilight Longsword",
            "Ornate Longsword",
            "Montante",
            "Primordial Blade",
            "Test\nBejewelled",
        ] {
            let item = Item::parse(&format!(
                "Item Class: Two Hand Swords\nRarity: Rare\nTrial Edge\n{base}\nItem Level: 80\nImplicits: 0\n+10 to Strength"
            ))?;
            let sockets = b.layout(&item, "two_hand_sword");
            assert!(sockets.locked.is_some() && sockets.capacity == 0);
            assert!(
                b.render(&item, "two_hand_sword", &["Desert Rune".into()])
                    .is_err()
            );
        }
    }
    Ok(())
}
