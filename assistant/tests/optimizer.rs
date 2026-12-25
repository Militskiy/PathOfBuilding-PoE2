use anyhow::Result;
use clap::Parser;
use pob2_optimizer::{
    build,
    cli::Cli,
    engine::{self, DEMO},
    input::Batch,
    money,
    optimizer::fit,
    profiles,
    snapshots::{self, Selection},
    stash, storage, trade,
};
use serde_json::{Value, json};
use std::path::Path;
const L: &str = "Practice";
const N: &str = "Sample";
const AT: i64 = 1_798_142_400;
const RING: &str = include_str!("../fixtures/ring.txt");
fn gear(kind: &str, base: &str, name: &str, effect: &str) -> String {
    format!(
        "Item Class: {kind}\nRarity: Rare\n{name}\n{base}\nItem Level: 65\nImplicits: 0\n{effect}"
    )
}
fn setup(home: &Path, changes: build::Changes) -> Result<()> {
    let mut db = storage::open(home, true)?;
    let xml = build::variant(DEMO, &changes, None, Some(65))?;
    let p = snapshots::local(L, N, None, &xml, None)?;
    let s = snapshots::commit(&mut db, &p, None, &Selection::default().ticket(), AT)?.snapshot;
    profiles::replace(
        &mut db,
        &s,
        &serde_json::from_value(
            json!({"baseline":{"fire":60,"cold":64,"lightning":65,"speed":15,"life":800}}),
        )?,
        AT + 1,
    )?;
    Ok(())
}
fn cmd(home: &Path, action: &str, options: &[&str]) -> Result<Value> {
    let parser = Cli::try_parse_from(
        ["optimizer", "--home", home.to_str().unwrap(), action]
            .into_iter()
            .chain((action != "currency").then_some(N))
            .chain(["--league", L])
            .chain(options.iter().copied()),
    )?;
    Ok(serde_json::from_str(&parser.execute()?)?)
}
fn submit(home: &Path, slots: &[&str], budget: Value, listings: Vec<Value>) -> Result<Value> {
    let path = home.join("plan.json");
    std::fs::write(
        &path,
        json!({"league":L,"slots":slots,"budget":budget,"listings":listings}).to_string(),
    )?;
    cmd(
        home,
        "search",
        &["fixture", "--file", path.to_str().unwrap(), "--replace"],
    )
}
#[test]
fn no_double_counted_offense_or_unsupported_measurement() -> Result<()> {
    let temp = tempfile::tempdir()?;
    setup(temp.path(), Default::default())?;
    let db = storage::open(temp.path(), false)?;
    let s = snapshots::require(&db, L, N)?;
    let mut p = profiles::profile(&db, &s)?;
    p.weights.insert("crit_chance".into(), 2.);
    let changes = [
        ("crit_chance".into(), 40.),
        ("life".into(), 15.),
        ("attack_speed".into(), 25.),
    ]
    .into();
    let mut a = engine::Stats {
        skill: "Blade".into(),
        values: [("life".into(), 100.), ("dps".into(), 200.)].into(),
        ..Default::default()
    };
    let mut b = a.clone();
    b.values.insert("life".into(), 120.);
    b.values.insert("dps".into(), 220.);
    let result = fit::evaluate(&p, &changes, Some((&a, &b)), &b.values, &p.minimums)?;
    assert_eq!(result.score, 12.);
    assert_eq!(
        result.contributions,
        [("life".into(), 2.), ("dps_pct".into(), 10.)].into()
    );
    assert_eq!(result.measured_score, Some(12.));
    a.values.insert("dps".into(), 0.);
    let result = fit::evaluate(&p, &changes, Some((&a, &b)), &b.values, &p.minimums)?;
    assert!(result.dps_delta.is_none() && result.dps_pct.is_none());
    assert_eq!(result.score, 2.);
    b.skill = "Other".into();
    assert!(fit::evaluate(&p, &changes, Some((&a, &b)), &b.values, &p.minimums).is_err());
    Ok(())
}
#[test]
fn three_stacks_cannot_hide_two_one_point_gaps_or_replace_a_protected_rune() -> Result<()> {
    let home = tempfile::tempdir()?;
    let h = home.path();
    let changes = [
        ("Gloves", "Stocky Mitts"),
        ("Boots", "Rough Greaves"),
        ("Helmet", "Iron Helmet"),
        ("Body Armour", "Rusted Cuirass"),
    ]
    .map(|(slot, base)| {
        let rune = if slot == "Body Armour" {
            "Rune: Stone Ward\n"
        } else {
            ""
        };
        (
            slot.into(),
            Some(format!(
                "Rarity: Rare\nTest {slot}\n{base}\nItem Level: 65\nSockets: S\n{rune}Implicits: 0"
            )),
        )
    })
    .into();
    setup(h, changes)?;
    let _ = cmd(
        h,
        "currency",
        &[
            "--tab",
            "Runes",
            "--set",
            "desert-rune=1",
            "lesser-glacial-rune=1",
            "lesser-storm-rune=1",
        ],
    )?;
    let before = std::fs::read(storage::database(h))?;
    let view = cmd(
        h,
        "loadout",
        &[
            "--slots",
            "Gloves",
            "Boots",
            "Helmet",
            "Body Armour",
            "--minimum",
            "elemental=75",
            "--protect",
            "Stone Ward",
            "--replace-runes",
            "--estimates",
        ],
    )?;
    let near = &view["nearest_shortfall"];
    assert_eq!(near["deficits"], json!({"fire":1.0,"cold":1.0}));
    assert_eq!(near["final"]["runes"]["Body Armour"], json!(["Stone Ward"]));
    assert_eq!(
        near["resources"]["owned"],
        json!({"desert-rune":1,"lesser-glacial-rune":1,"lesser-storm-rune":1})
    );
    assert!(view["recommendations"]["best_overall"].is_null());
    assert_eq!(view["coverage"]["complete"], true);
    assert_eq!(before, std::fs::read(storage::database(h))?);
    Ok(())
}
#[test]
fn owned_ring_and_two_asks_meet_floors_at_twelve_while_preserving_speed() -> Result<()> {
    let home = tempfile::tempdir()?;
    let h = home.path();
    let gloves = |name: &str, mods: &str| gear("Gloves", "Stocky Mitts", name, mods);
    let speed = "5% increased Movement Speed";
    setup(
        h,
        [("Gloves".into(), Some(gloves("Old Grip", speed)))].into(),
    )?;
    let mut db = storage::open(h, true)?;
    let owned = gear(
        "Rings",
        "Iron Ring",
        "Silver Orbit",
        "+5% to Lightning Resistance",
    );
    let id = stash::stage(
        &mut db,
        L,
        "Gear",
        "file",
        Batch::supplied(&owned)?,
        Default::default(),
        AT,
    )?
    .batch
    .unwrap();
    stash::accept(&mut db, L, id, None, AT)?;
    let mut offers=[("slow",1,"+90 to maximum Life\n+20% to all Elemental Resistances"),
        ("cheap",5,"5% increased Movement Speed\n+10% to Fire Resistance"),
        ("expensive",35,"5% increased Movement Speed\n+10% to all Elemental Resistances\n+40 to maximum Life"),
        ("over",41,"5% increased Movement Speed\n+24% to all Elemental Resistances\n+90 to maximum Life")]
        .map(|(id,price,mods)|json!({"id":id,"price":{"ex":price},"item":gloves(id,mods),"slots":["Gloves"]})).to_vec();
    offers.push(json!({"id":"sash","slots":["Belt"],"price":{"ex":7},"item":gear("Belts","Rawhide Belt","Sky","+6% to Cold Resistance")}));
    submit(
        h,
        &["Gloves", "Belt", "Ring 1", "Ring 2"],
        json!({"unit":"ex","balances":{"ex":45},"reserve":{"ex":5},"cap":40,"convert":false}),
        offers,
    )?;
    let before = std::fs::read(storage::database(h))?;
    let report = cmd(
        h,
        "optimize",
        &[
            "fixture",
            "--minimum",
            "elemental=70",
            "--no-speed-loss",
            "--estimates",
        ],
    )?;
    let cheapest = &report["recommendations"]["cheapest"];
    assert_eq!(cheapest["cost"], "12", "{}", report["comparisons"]);
    assert_eq!(cheapest["swaps"]["Gloves"], "cheap");
    assert_eq!(cheapest["swaps"]["Belt"], "sash");
    assert_eq!(
        cheapest["swaps"]
            .as_object()
            .unwrap()
            .values()
            .filter(|v| **v == "stash:1")
            .count(),
        1
    );
    assert_eq!(report["minimums"]["speed"], 15.);
    assert_eq!(report["exclusions"]["reused item"].as_u64().unwrap(), 10);
    assert_eq!(report["spendable"]["ex"], "40");
    assert_eq!(report["shortfalls"][0]["over_cap_by"], "1");
    assert!(report["gear_rank"]["recommendations"]["best_overall"].is_object());
    assert_eq!(before, std::fs::read(storage::database(h))?);
    Ok(())
}
#[test]
fn a_single_artificer_cannot_fund_both_socket_and_listing() -> Result<()> {
    let home = tempfile::tempdir()?;
    let h = home.path();
    setup(h, Default::default())?;
    let offer = json!({"id":"one","item":gear("Gloves","Stocky Mitts","Fresh","+60 to maximum Life"),"price":{"artificer":1},"slots":["Gloves"]});
    submit(
        h,
        &["Gloves"],
        json!({"unit":"ex","balances":{"artificer":1},"rates":{"artificer":3},"rates_at":storage::timestamp(AT),"convert":false}),
        vec![offer],
    )?;
    let report = cmd(
        h,
        "loadout",
        &[
            "fixture",
            "--stock",
            "artificer=1",
            "desert-rune=1",
            "--add-sockets",
            "--minimum",
            "fire=74",
            "life=835",
            "--estimates",
        ],
    )?;
    assert!(report["recommendations"]["best_overall"].is_null());
    assert_eq!(
        report["shortfalls"][0]["short_by"],
        json!({"artificer":"1"})
    );
    assert_eq!(report["missing_materials"], json!({}));
    Ok(())
}
#[test]
fn preview_does_not_replace_offers_and_cheaper_options_retain_original_asks() -> Result<()> {
    let home = tempfile::tempdir()?;
    let h = home.path();
    setup(h, Default::default())?;
    let draft = [
        "rings",
        "--slots",
        "Ring 1",
        "Ring 2",
        "--balance",
        "ex=12",
        "--estimates",
        "--future-level",
        "75",
    ];
    let result = cmd(h, "trade-plan", &draft)?;
    assert_eq!(result["saved"], true);
    let file = h.join("copy.txt");
    let mut offset = 0;
    for (name, n, ask) in [
        ("strong", 140, 12),
        ("mid", 118, 5),
        ("budget", 85, 1),
        ("over", 170, 13),
    ] {
        let text = RING
            .replace("Trial Band", name)
            .replace("+19", &format!("+{n}"));
        std::fs::write(&file, text)?;
        cmd(
            h,
            "offer",
            &[
                "rings",
                name,
                "--file",
                file.to_str().unwrap(),
                "--currency",
                "ex",
                "--price",
                &ask.to_string(),
                "--slots",
                "Ring 1",
            ],
        )?;
        offset += 1;
    }
    let before = std::fs::read(storage::database(h))?;
    let mut preview = draft.to_vec();
    preview.push("--preview");
    assert_eq!(cmd(h, "trade-plan", &preview)?["saved"], false);
    let report = cmd(h, "rank", &["rings", "--estimates", "--exhaustive"])?;
    assert_eq!(report["listings"], offset);
    assert_eq!(
        report["recommendations"]["best_overall"]["swaps"]["Ring 1"],
        "strong"
    );
    assert_eq!(report["shortfalls"][0]["short_by"]["ex"], "1");
    let mid = &report["cheaper_alternatives"][1];
    assert_eq!(mid["saved"], "7");
    assert_eq!(mid["versus_best"]["life"], -22.);
    let view = cmd(h, "search", &["rings", "--links", "strong", "mid"])?;
    assert_eq!(view["offer_links"].as_object().unwrap().len(), 2);
    for link in view["offer_links"].as_object().unwrap().values() {
        trade::buyout(link["url"].as_str().unwrap(), L)?;
        assert_eq!(link["availability_verified"], false);
    }
    assert_eq!(before, std::fs::read(storage::database(h))?);
    assert!(cmd(h, "purchase", &["rings", "mid", "--paid", "ex=0"]).is_err());
    assert_eq!(
        cmd(
            h,
            "purchase",
            &["rings", "mid", "--paid", "ex=4.5", "--equip", "Ring 2"]
        )?["recorded"],
        true
    );
    assert_eq!(
        cmd(h, "purchases", &[])?["total_paid"],
        json!(money::quoted(&["ex=4.5".into()])?)
    );
    assert_eq!(
        cmd(h, "search", &["rings", "--links", "mid"])?["offer_links"]["mid"]["matching_equipped_slots"],
        json!(["Ring 2"])
    );
    cmd(h, "offer", &["rings", "mid", "--withdraw"])?;
    assert_eq!(
        cmd(h, "purchases", &[])?["items"].as_array().unwrap().len(),
        1
    );
    Ok(())
}

#[test]
fn character_loot_is_separate_incremental_and_reads_history_once() -> Result<()> {
    use pob2_optimizer::{
        character_loot::Check,
        input::HistoryReader,
        loot::{self, Source},
    };
    struct Feed(usize);
    impl HistoryReader for Feed {
        fn read_once(&mut self) -> Result<Batch> {
            self.0 += 1;
            Ok(Batch::filtered([RING, RING], true))
        }
    }
    let h = tempfile::tempdir()?;
    setup(h.path(), Default::default())?;
    let db = storage::open(h.path(), false)?;
    let saved = snapshots::require(&db, L, N)?;
    let mut feed = Feed(0);
    let mut opt = loot::Options {
        owner: N.into(),
        league: Some(L.into()),
        record: true,
        offline: true,
        ..Default::default()
    };
    let check = |options: &loot::Options, feed: &mut Feed| -> Result<loot::Run> {
        Ok(Check {
            saved: &saved,
            options,
            estimates: true,
            skill: None,
        }
        .run(h.path(), Source::History, feed, AT + 3)?
        .0)
    };
    let view = check(&opt, &mut feed)?;
    assert_eq!((view.duplicates, view.recorded, feed.0), (1, 1, 1));
    let raw = view.json()?;
    assert_eq!(raw["save"][0]["comparisons"].as_object().unwrap().len(), 2);
    assert!(raw["save"][0]["score"].as_f64().unwrap() > 0.);
    let id = view.table[0].loot_id.unwrap();
    let v = loot::history::get(&db, L, N, id, false)?;
    assert_eq!(v.assessment, view.table[0].assessment);
    assert!(loot::history::get(&db, L, "", id, false).is_err());
    let skip = check(&opt, &mut feed)?;
    assert_eq!(
        (skip.previously_seen.len(), skip.recorded, feed.0),
        (1, 0, 2)
    );
    opt.record = false;
    opt.private = true;
    let before = std::fs::read(storage::database(h.path()))?;
    let private = check(&opt, &mut feed)?;
    assert_eq!(
        (private.recorded, private.table[0].loot_id, feed.0),
        (0, None, 3)
    );
    assert_eq!(before, std::fs::read(storage::database(h.path()))?);
    Ok(())
}

#[test]
fn streamed_search_checks_requirements_past_the_detail_limit() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let h = temp.path();
    setup(h, Default::default())?;
    let mut listings = vec![];
    for (slot, kind, base) in [
        ("Gloves", "Gloves", "Stocky Mitts"),
        ("Belt", "Belts", "Rawhide Belt"),
    ] {
        for i in 0..33 {
            let id = format!("{slot}{i}");
            let rolls = if i < 31 {
                format!("Requires: Level 1, 999 Int\n+{} to maximum Life", 90 + i)
            } else {
                format!("+{i} to maximum Life")
            };
            let raw = gear(kind, base, &id, &rolls);
            listings
                .push(json!({"id":id,"slots":[slot],"price":{"ex":if i==32{2}else{1}},"item":raw}));
        }
    }
    submit(
        h,
        &["Gloves", "Belt"],
        json!({"unit":"ex","balances":{"ex":4}}),
        listings,
    )?;
    let start = std::time::Instant::now();
    let report = cmd(h, "rank", &["fixture", "--estimates"])?;
    println!(
        "Streamed 1,155 combinations in {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    assert_eq!(report["coverage"]["examined"], 1155);
    assert_eq!(report["coverage"]["complete"], true);
    assert_eq!(report["coverage"]["omitted"], 0);
    assert_eq!(report["coverage"]["details_omitted"], 131);
    assert_eq!(report["comparisons"].as_array().unwrap().len(), 1024);
    assert_eq!(report["qualifying"], 8);
    let winner = &report["recommendations"]["best_overall"];
    assert_eq!(
        winner["swaps"],
        json!({"Gloves":"Gloves32","Belt":"Belt32"})
    );
    assert_eq!(winner["cost"], "4");
    assert_eq!(report["recommendations"]["cheapest"]["cost"], "1");
    assert!(report["cheaper_alternatives"].as_array().unwrap().len() >= 2);
    let limited = cmd(
        h,
        "rank",
        &["fixture", "--estimates", "--combination-limit", "10"],
    )?;
    assert_eq!(limited["coverage"]["complete"], false);
    assert_eq!(limited["coverage"]["unexamined"], 1145);
    assert!(limited["recommendations"]["best_overall"].is_null());
    Ok(())
}

#[test]
fn one_off_scout_snapshot_replaces_rates_without_expanding_wallet() -> Result<()> {
    use pob2_optimizer::market::scout;
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    setup(home, Default::default())?;
    let mut db = storage::open(home, true)?;
    stash::correct(
        &mut db,
        L,
        "Currency",
        &[("ex".into(), 10), ("chaos".into(), 99), ("div".into(), 200)].into(),
        AT,
    )?;
    let ask = json!({"id":"ring","slots":["Ring 1"],"price":{"chaos":2},"observed_at":storage::timestamp(AT),"item":RING});
    let terms = json!({"balances":"stash","reserve":{"ex":3},"convert":true});
    submit(home, &["Ring 1"], terms, vec![ask.clone()])?;
    let cached = || {
        cmd(
            home,
            "rank",
            &["fixture", "--estimates", "--use-cached-rates"],
        )
    };
    assert!(cached().is_err());
    scout::save(
        &db,
        "Second",
        &[
            ("ex".into(), 1.),
            ("chaos".into(), 3.),
            ("div".into(), 200.),
        ]
        .into(),
        AT,
    )?;
    assert!(cached().is_err());
    scout::save(
        &db,
        L,
        &[
            ("ex".into(), 1.),
            ("chaos".into(), 4.),
            ("div".into(), 300.),
        ]
        .into(),
        AT,
    )?;
    let r = cached()?;
    assert_eq!(r["spendable"], json!({"ex":"7"}));
    assert_eq!(r["exclusions"]["over budget"], 1);
    let stamp = storage::timestamp(AT - 100);
    let terms = json!({"balances":{"ex":7},"convert":true,"rates":{"chaos":3},"rates_at":stamp});
    submit(home, &["Ring 1"], terms.clone(), vec![ask.clone()])?;
    let without_replace = cmd(
        home,
        "search",
        &[
            "fixture",
            "--file",
            home.join("plan.json").to_str().unwrap(),
        ],
    );
    assert!(
        without_replace
            .unwrap_err()
            .to_string()
            .contains("--replace")
    );
    let saved = cmd(home, "rank", &["fixture", "--estimates"])?;
    assert!(saved.get("rate_info").is_none());
    let r = cached()?;
    assert_eq!(r["exclusions"]["over budget"], 1);
    let info = &r["rate_info"];
    assert_eq!(info["status"], "offline");
    assert_eq!(info["source"], "POE2 Scout");
    assert_eq!(info["saved_rates_at"], stamp);
    assert_eq!(info["rates_at"], storage::timestamp(AT));
    assert_eq!(r["rates_at"], info["rates_at"]);
    assert_eq!(
        cmd(home, "rank", &["fixture", "--estimates"])?["rates_at"],
        stamp
    );
    let mut custom = terms;
    custom["rates"]["aug"] = json!(2);
    submit(home, &["Ring 1"], custom, vec![ask])?;
    assert!(cached().is_err());
    Ok(())
}

#[test]
fn character_replay_is_scoped_and_possible_version_never_marked_for_disposal() -> Result<()> {
    use pob2_optimizer::{
        character_loot::Check,
        input::HistoryReader,
        loot::{self, Action, Prefer, Source},
    };
    let h = tempfile::tempdir()?;
    setup(h.path(), Default::default())?;
    let db = storage::open(h.path(), false)?;
    let saved = snapshots::require(&db, L, N)?;
    struct Feed;
    impl HistoryReader for Feed {
        fn read_once(&mut self) -> Result<Batch> {
            let item = gear("Boots", "Rough Greaves", "Cold Step", "+1 to maximum Life")
                .replace("Item Level:", "--------\nItem Level:");
            Ok(Batch::filtered(
                [item.replace("+1", "+2").as_str(), item.as_str()],
                true,
            ))
        }
    }
    let opt = loot::Options {
        league: Some(L.into()),
        owner: N.into(),
        record: true,
        prefer: Prefer::Shards,
        offline: true,
        ..Default::default()
    };
    let run = Check {
        saved: &saved,
        options: &opt,
        estimates: true,
        skill: None,
    }
    .run(h.path(), Source::History, &mut Feed, AT)?
    .0;
    assert_eq!(run.recorded, 2);
    let first = loot::history::get(&db, L, N, 1, false)?;
    assert_eq!(first.action, Action::Disenchant, "{}", first.reason);
    let second = loot::history::get(&db, L, N, 2, false)?;
    assert_eq!(second.possible_previous_ids, [1]);
    assert_eq!(second.action, Action::Review);
    assert!(second.reason.contains("Possible crafted"));
    let before = std::fs::read(storage::database(h.path()))?;
    for args in [["--loot-id", "2"], ["--recent", "1"]] {
        let run = cmd(
            h.path(),
            "loot",
            &[args[0], args[1], "--estimates", "--offline"],
        )?;
        assert_eq!(run["review"][0]["loot_id"], 2);
        for bad in ["--private", "--record", "--incremental"] {
            assert!(
                cmd(
                    h.path(),
                    "loot",
                    &[args[0], args[1], "--estimates", "--offline", bad]
                )
                .is_err()
            );
        }
    }
    assert_eq!(std::fs::read(storage::database(h.path()))?, before);
    Ok(())
}
