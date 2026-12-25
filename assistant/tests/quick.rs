use pob2_optimizer::{
    input::{Batch, HistoryReader},
    item::Item,
    loot::{
        history::{self, Spending},
        *,
    },
    price::{self, Observation, Rate},
    storage, trade,
};
use serde_json::json;
use std::{fs, path::Path};
const NOW: i64 = 1_798_142_400;
const RING: &str = include_str!("../fixtures/ring.txt");
const SWORD: &str = include_str!("../fixtures/greatsword.txt");
const EIGHT: &str = include_str!("../fixtures/eight.json");
const LEAGUE: &str = "Practice";
const UNIQUE: &str = "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 80\n--------\n+42 to Strength";
const PRIVATE: &str = "personal@example.test // forbidden";
struct Reader {
    calls: usize,
}
impl HistoryReader for Reader {
    fn read_once(&mut self) -> anyhow::Result<Batch> {
        self.calls += 1;
        Ok(Batch::filtered(
            [PRIVATE, &RING.replace("+19", "+50"), RING, RING, SWORD],
            true,
        ))
    }
}
struct Never;
impl HistoryReader for Never {
    fn read_once(&mut self) -> anyhow::Result<Batch> {
        panic!("unexpected history request")
    }
}
fn cfg() -> Options {
    Options {
        league: Some(LEAGUE.to_owned()),
        ..Default::default()
    }
}
fn check(home: &Path, text: &str, opt: Options) -> Run {
    run(home, &opt, Source::Supplied(text.into()), &mut Never, NOW).unwrap()
}
fn observe(
    db: &rusqlite::Connection,
    raw: &str,
    asks: &[u32],
    unit: &str,
    at: i64,
    broader: bool,
) -> Observation {
    let s = trade::filters::loot(LEAGUE, &Item::parse(raw).unwrap(), true)
        .unwrap()
        .unwrap();
    let o = Observation {
        league: LEAGUE.into(),
        key: s.key,
        url: if broader {
            s.broader_url.unwrap()
        } else {
            s.url
        },
        observed_at: storage::timestamp(at),
        broader,
        matches: Some(asks.len() as u32),
        gold_fee: None,
        asks: asks.iter().map(|n| format!("{unit}={n}")).collect(),
    };
    price::record(db, &o, NOW).unwrap();
    o
}
#[test]
fn one_filtered_read_versions_and_replay() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("fresh");
    let mut reader = Reader { calls: 0 };
    let mut o = Options {
        record: true,
        ..Default::default()
    };
    assert!(run(&home, &o, Source::History, &mut reader, NOW).is_err());
    o.league = Some(" ".into());
    assert!(run(&home, &o, Source::History, &mut reader, NOW).is_err());
    assert_eq!(reader.calls, 0);
    assert!(!home.exists());
    o.league = Some(LEAGUE.into());
    let start = run(&home, &cfg(), Source::Recent(25), &mut reader, NOW).unwrap();
    assert!(start.table.is_empty());
    assert_eq!(reader.calls, 0);
    assert!(!home.exists());
    let r = run(&home, &o, Source::History, &mut reader, NOW).unwrap();
    assert_eq!(
        (r.recorded, r.duplicates, r.skipped, reader.calls),
        (3, 1, 1, 1)
    );
    let new = r.table[0].loot_id.unwrap();
    let old = r.table[1].loot_id.unwrap();
    assert_eq!(r.table[0].possible_previous_ids, [old]);
    assert!(!r.table[0].identity_confirmed);
    assert!(!r.json().unwrap().to_string().contains(PRIVATE));
    let bytes = fs::read(storage::database(&home)).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains(PRIVATE));
    let again = run(&home, &o, Source::History, &mut reader, NOW).unwrap();
    assert_eq!(
        (
            reader.calls,
            again.recorded,
            again.table.len(),
            again.previously_seen.len()
        ),
        (2, 0, 0, 3)
    );
    let ids = Source::Ids(vec![old, old, new]);
    let replay = run(&home, &cfg(), ids.clone(), &mut reader, NOW).unwrap();
    assert_eq!(
        replay.table.iter().map(|d| d.loot_id).collect::<Vec<_>>(),
        [Some(old), Some(new)]
    );
    assert!(
        run(
            &home,
            &Options {
                league: Some("Other".into()),
                ..cfg()
            },
            ids,
            &mut reader,
            NOW
        )
        .is_err()
    );
    let mut db = storage::open(&home, true).unwrap();
    let h = history::list(&db, LEAGUE, "", "trial", 99).unwrap();
    assert_eq!(h.items.len(), 2);
    assert_eq!(h.total_spent_ex, 0);
    assert!(history::get(&db, LEAGUE, "Demo", new, false).is_err());
    let compare = history::compare(&mut db, LEAGUE, "", [old, new], Spending::Show, NOW).unwrap();
    assert_eq!(compare.rolls_added, ["+50 to maximum Life"]);
    assert_eq!(compare.rolls_removed, ["+19 to maximum Life"]);
    assert!(compare.spent_ex.is_none());
    for _ in 0..2 {
        let saved =
            history::compare(&mut db, LEAGUE, "", [old, new], Spending::Report(3), NOW).unwrap();
        assert_eq!(saved.total_spent_ex, 3);
        assert_eq!(history::direction(&db, [new, old]).unwrap(), [old, new]);
    }
    assert!(history::compare(&mut db, LEAGUE, "", [old, new], Spending::Report(5), NOW).is_err());
    assert!(history::compare(&mut db, LEAGUE, "", [new, old], Spending::Report(3), NOW).is_err());
    assert_eq!(
        history::compare(&mut db, LEAGUE, "", [old, new], Spending::Forget, NOW)
            .unwrap()
            .total_spent_ex,
        0
    );
    assert_eq!(reader.calls, 2);
}
#[test]
fn private_read_only_last_and_supplied_input() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("fresh");
    let private = Options {
        record: true,
        private: true,
        ..cfg()
    };
    let p = check(&home, RING, private.clone());
    assert!(!home.exists());
    assert_eq!(p.recorded, 0);
    assert!(p.table[0].loot_id.is_none());
    let mut reader = Reader { calls: 0 };
    let one = run(
        &home,
        &Options {
            last: Some(1),
            record: true,
            ..cfg()
        },
        Source::History,
        &mut reader,
        NOW,
    )
    .unwrap();
    assert_eq!(one.recorded, 1);
    let path = tmp.path().join("input.json");
    fs::write(&path, EIGHT).unwrap();
    let all = run(
        &home,
        &Options {
            read_only: true,
            record: true,
            ..cfg()
        },
        Source::File(path),
        &mut reader,
        NOW,
    )
    .unwrap();
    assert_eq!((reader.calls, all.table.len(), all.recorded), (1, 8, 0));
    let db = storage::open(&home, true).unwrap();
    db.execute("INSERT INTO batches(league,tab,source,observed,state,entries) VALUES('Practice','Gear','file',1,'pending',?)",
        [serde_json::to_string(&Batch::supplied(RING).unwrap().entries).unwrap()]).unwrap();
    let supplied = run(
        &home,
        &cfg(),
        Source::Batch(db.last_insert_rowid()),
        &mut reader,
        NOW,
    )
    .unwrap();
    assert_eq!((reader.calls, supplied.table.len()), (1, 1));
    drop(db);
    let before = fs::read(storage::database(&home)).unwrap();
    let p = run(&home, &private, Source::History, &mut reader, NOW + 60).unwrap();
    assert_eq!(reader.calls, 2);
    assert!(
        p.table
            .iter()
            .all(|d| d.loot_id.is_none() && d.possible_previous_ids.is_empty())
    );
    assert_eq!(fs::read(storage::database(&home)).unwrap(), before);
    assert_eq!(fs::read_dir(home.join("v1")).unwrap().count(), 1);
    let nop = check(
        &home,
        SWORD,
        Options {
            no_prices: true,
            ..cfg()
        },
    );
    assert!(!serde_json::to_string(&nop).unwrap().contains("https://"));
    let regrade = run(
        &home,
        &Options {
            record: true,
            full_history: true,
            ..cfg()
        },
        Source::History,
        &mut reader,
        NOW,
    )
    .unwrap();
    assert_eq!(regrade.table.len(), 3);
}
#[test]
fn grade_value_and_advice_are_independent() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let db = storage::open(home, true).unwrap();
    db.execute("INSERT INTO estimates VALUES('Practice','Headhunter','Heavy Belt','default',0,'estimate','fixture',?,'div',99,27)",[NOW]).unwrap();
    let salvage = "Item Class: Boots\nRarity: Magic\nTrial Boots\n--------\nQuality: +20%\nSockets: S\n--------\nItem Level: 60\n+3 to maximum Life";
    let r = check(
        home,
        &json!([SWORD, RING, UNIQUE, salvage]).to_string(),
        cfg(),
    );
    assert_eq!(r.table[0].substats.points, Some(0.));
    assert_eq!(r.table[0].action, Action::Hold);
    assert_eq!(
        r.table[1].search.as_ref().unwrap().engine.as_deref(),
        Some("EE2")
    );
    assert_eq!(r.table[2].action, Action::Keep);
    assert_eq!(r.table[2].value(NOW).unwrap().bands[0].median, 99.);
    assert!(r.table[2].substats.points.is_none());
    assert_eq!(r.table[3].action, Action::Review);
    assert!(r.table[3].reason.contains("salvage"));
    assert_eq!(r.price_checks.len(), 1);
    assert!(r.standout.is_none());
    let r = check(
        home,
        &json!([RING, RING.replace("Trial Band", "Second Band")]).to_string(),
        cfg(),
    );
    assert_eq!(r.price_checks[0].indices, [1, 2]);
    assert_eq!(r.price_checks.len(), 1);
    let base_only = RING.replace(
        "+19 to maximum Life\n+8 to Strength",
        "13% increased Light Radius",
    );
    observe(&db, &base_only, &[90, 95, 98], "ex", NOW, false);
    let r = check(home, &base_only, cfg());
    assert!(r.table[0].value(NOW).is_none());
    assert_ne!(r.table[0].action, Action::Sell);
}
#[test]
fn standout_and_overlapping_spreads() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let db = storage::open(home, true).unwrap();
    let blades: Vec<String> = serde_json::from_str(EIGHT).unwrap();
    for (i, b) in blades.iter().enumerate() {
        let amounts: &[u32] = match i {
            0 => &[10, 10, 11, 11],
            1 => &[4, 5, 5, 9],
            _ => &[1, 1, 1],
        };
        observe(&db, b, amounts, "ex", NOW - 5, false);
    }
    let batch = json!([&blades[0], &blades[1], RING]).to_string();
    let r = check(home, &batch, cfg());
    assert_eq!(r.standout.unwrap().ratio, 2.1);
    assert_eq!(r.table.len(), 3);
    assert!(r.price_checks.is_empty());
    assert_eq!(r.table[0].action, Action::Sell);
    let top = r.table[0].value(NOW).unwrap();
    assert_eq!(top.confidence, "medium");
    assert!(!top.availability_verified);
    assert_eq!(top.bands[0].median, 10.5);
    assert_eq!(top.bands[0].sample, Some(4));
    let r = check(
        home,
        &batch,
        Options {
            checks: Checks::All,
            ..cfg()
        },
    );
    assert_eq!(r.price_checks.len(), 3);
    let r = check(
        home,
        &batch,
        Options {
            checks: Checks::Leader,
            ..cfg()
        },
    );
    assert_eq!(r.price_checks[0].indices, [1]);
    observe(&db, &blades[1], &[3, 4, 4, 10], "ex", NOW - 3, false);
    let r = check(home, &batch, cfg());
    assert!(r.standout.is_none());
    assert_eq!(r.price_checks.len(), 1);
    observe(&db, &blades[0], &[25], "ex", NOW, false);
    assert!(check(home, &batch, cfg()).standout.is_none());
}
#[test]
fn samples_age_scope_currency_and_provenance() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let db = storage::open(home, true).unwrap();
    let blades: Vec<String> = serde_json::from_str(EIGHT).unwrap();
    let pair = json!([&blades[0], &blades[1]]).to_string();
    let direct = observe(&db, &blades[0], &[1, 1, 1], "div", NOW - 60, false);
    let relaxed = observe(&db, &blades[0], &[90, 90, 90], "div", NOW, true);
    let other = observe(&db, &blades[1], &[99, 100, 101], "ex", NOW, false);
    assert!(
        price::record(
            &db,
            &Observation {
                url: other.url,
                ..direct.clone()
            },
            NOW
        )
        .is_err()
    );
    assert!(
        price::record(
            &db,
            &Observation {
                observed_at: storage::timestamp(NOW + 1),
                ..direct.clone()
            },
            NOW
        )
        .is_err()
    );
    assert!(
        price::record(
            &db,
            &Observation {
                url: relaxed.url,
                ..direct.clone()
            },
            NOW
        )
        .is_err()
    );
    assert!(check(home, &pair, cfg()).standout.is_none());
    price::save_rate(
        &db,
        LEAGUE,
        &Rate {
            unit: "div".into(),
            ex: 300.,
            observed: NOW,
            source: "GGG".into(),
            route: "div to ex".into(),
        },
    )
    .unwrap();
    let r = check(home, &pair, cfg());
    assert_eq!(r.standout.unwrap().ex_value, Some(300.));
    assert_eq!(r.table[0].evidence.len(), 2);
    let old = run(
        home,
        &cfg(),
        Source::Supplied(pair.clone()),
        &mut Never,
        NOW + 900,
    )
    .unwrap();
    assert!(old.standout.is_some());
    assert!(old.table.iter().all(|d| d.value(NOW + 900).unwrap().stale
        && !d.value(NOW + 900).unwrap().sellable()
        && d.value(NOW + 900).unwrap().confidence == "low"));
    let expired = run(
        home,
        &cfg(),
        Source::Supplied(pair),
        &mut Never,
        NOW + 86400,
    )
    .unwrap();
    assert!(expired.table.iter().all(|d| d.value(NOW + 86400).is_none()));
    let stack =
        "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 4/10";
    let r = check(
        home,
        &json!([&blades[0], &blades[1], stack]).to_string(),
        cfg(),
    );
    assert!(r.standout.is_none());
    assert_eq!(r.table[0].ex(NOW), Some(1200.));
    observe(&db, &blades[2], &[7, 8, 8], "chaos", NOW, false);
    observe(&db, &blades[3], &[1, 1, 1], "chaos", NOW, false);
    observe(&db, &blades[4], &[6, 6, 6], "regal", NOW, false);
    observe(&db, &blades[5], &[2, 2, 2], "regal", NOW, false);
    assert!(
        check(home, &serde_json::to_string(&blades[2..6]).unwrap(), cfg())
            .standout
            .is_none()
    );
}

#[test]
fn refresh_keeps_unrecorded_stacks_standout_notes_and_sources() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let blades: Vec<String> = serde_json::from_str(EIGHT).unwrap();
    let stack =
        "Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 1/10";
    let args = Options {
        record: true,
        offline: true,
        ..cfg()
    };
    let raw = json!([stack, &blades[0], &blades[1], RING, RING]).to_string();
    let first = check(home, &raw, args.clone());
    let db = storage::open(home, true).unwrap();
    observe(&db, &blades[0], &[10, 11, 11], "ex", NOW - 200, false);
    observe(&db, &blades[1], &[4, 5, 6], "ex", NOW - 200, false);
    let next = reprice(home, &first, &args, NOW + 1).unwrap();
    assert_eq!(
        (next.table.len(), next.duplicates, next.recorded),
        (4, 1, 3)
    );
    assert!(
        next.table
            .iter()
            .any(|d| d.quantity == Some(1) && d.loot_id.is_none())
    );
    let json = next.json().unwrap();
    assert_eq!(json["table"][0]["drop_source"], "file");
    assert_eq!(json["table"][0]["drop_observed"], NOW);
    assert_eq!(json["table"][0]["observed"], NOW - 200);
    let view = pob2_optimizer::report::Table::quick(&next, true);
    assert!(view.notes.iter().any(|s| s.contains("Standout")));
    let packet = view.packet().unwrap();
    assert_eq!(packet["searches"], json!([]));
    assert_eq!(packet["observations"].as_array().unwrap().len(), 2);
    assert_eq!(packet["row_ids"][2], serde_json::Value::Null);
    assert_eq!(
        history::list(&db, LEAGUE, "", "", 100).unwrap().items.len(),
        3
    );
}

#[test]
fn explicit_ids_survive_equal_copies_by_different_owners() {
    let temp = tempfile::tempdir().unwrap();
    let shared = check(
        temp.path(),
        RING,
        Options {
            record: true,
            ..cfg()
        },
    )
    .table[0]
        .loot_id
        .unwrap();
    let personal = check(
        temp.path(),
        RING,
        Options {
            owner: "Alice".into(),
            record: true,
            ..cfg()
        },
    )
    .table[0]
        .loot_id
        .unwrap();
    let r = run(
        temp.path(),
        &Options {
            owner: "Alice".into(),
            ..cfg()
        },
        Source::Ids(vec![shared, personal, shared]),
        &mut Never,
        NOW,
    )
    .unwrap();
    assert_eq!(r.table.len(), 2);
    assert_eq!(
        (r.table[0].loot_id, r.table[0].owner.as_str()),
        (Some(shared), "")
    );
    assert_eq!(
        (r.table[1].loot_id, r.table[1].owner.as_str()),
        (Some(personal), "Alice")
    );
    assert!(
        run(
            temp.path(),
            &Options {
                owner: "Bob".into(),
                ..cfg()
            },
            Source::Ids(vec![personal]),
            &mut Never,
            NOW
        )
        .is_err()
    );
}
