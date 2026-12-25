//! Synthetic market gates. A full local catalog can be added to the same
//! offline link audit by setting POB2_TEST_CATALOG_HOME.
use anyhow::Result;
use pob2_optimizer::{
    catalog,
    item::Item,
    market::browse::{self, BaseFilter},
    price::{self, Observation},
    storage,
    trade::{self, filters},
};
use serde_json::json;
use std::{fs, path::Path};
use tempfile::tempdir;
const LEAGUE: &str = "Training Ground";
const AT: i64 = 1_798_142_400;

fn seed(home: &Path) -> Result<()> {
    let dir = home.join("input");
    fs::create_dir_all(&dir)?;
    for (name, data) in [
        ("source", json!({"version":"1.0"})),
        (
            "base_items",
            json!({
            "sword":{"name":"Greatsword","item_class":"Two Hand Sword","drop_level":73},
            "gloves":{"name":"Wrapped Mitts","item_class":"Gloves","drop_level":4},
            "hidden":{"name":"Unknown","item_class":"HiddenItem"},
            "old":{"name":"Legacy","item_class":"Ring","release_state":"legacy"},
            "core":{"name":"Silver Rune","item_class":"SoulCore"}}),
        ),
        (
            "mods",
            json!({"Test1":{"name":"Strong","groups":["test"],"text":"+(1-2) to [Strength|Strength]"},
            "Test2":{"name":"Stronger","groups":["test"],"text":"+(3-5) to [Strength]"}}),
        ),
        (
            "mods_by_base",
            json!({"base":{"group":{"bases":["sword","gloves","hidden","old"],
            "mods":{"suffix":{"test":{"Test1":2,"Test2":74}}}}}}),
        ),
        (
            "uniques",
            json!({"test":{"name":"Headhunter","item_class":"Belt"}}),
        ),
        ("augments", json!({"core":{"required_level":55}})),
        (
            "skills",
            json!({"spark":{"active_skill":{"display_name":"Spark"}}}),
        ),
        ("stat_descriptions", json!([{"ids":["test"],"English":[]}])),
    ] {
        fs::write(dir.join(format!("{name}.json")), serde_json::to_vec(&data)?)?;
    }
    catalog::index(home, &dir)?;
    Ok(())
}
#[test]
fn replacement_is_atomic_and_eligibility_uses_drop_level_not_required_level() -> Result<()> {
    let home = tempdir()?;
    seed(home.path())?;
    let cat = catalog::require(home.path())?;
    assert_eq!(catalog::bases(&cat)?.len(), 2);
    assert_eq!(
        catalog::pool(&cat, "Wrapped Mitts", Some(73))?[0].effect,
        "+(1-2) to Strength"
    );
    assert_eq!(
        catalog::pool(&cat, "Wrapped Mitts", Some(74))?[1].tier_index,
        2
    );
    assert!(catalog::pool(&cat, "Unknown base", Some(100)).is_err());
    assert_eq!(catalog::lookup(&cat, "skills", "Spark", 3)?[0].key, "spark");
    assert_eq!(
        catalog::lookup(&cat, "augments", "Silver Rune", 3)?[0].key,
        "core"
    );
    let db = storage::open(home.path(), false)?;
    let table = browse::bases(&db, LEAGUE, Some(&cat), BaseFilter::default(), AT)?;
    let mut levels = vec![];
    for row in &table.rows {
        let search = row.search.as_ref().unwrap();
        let q = trade::buyout(&search.url, LEAGUE)?;
        let b = trade::buyout(search.broader_url.as_ref().unwrap(), LEAGUE)?;
        let t = &q["filters"]["type_filters"]["filters"];
        let min = t["ilvl"]["min"].as_u64().unwrap();
        assert_eq!(min, t["ilvl"]["max"].as_u64().unwrap());
        assert_eq!(
            b["filters"]["type_filters"]["filters"]["ilvl"],
            json!({"min":min})
        );
        assert_eq!(t["rarity"]["option"], "normal");
        levels.push(min);
        assert!(row.ex_value.is_none());
    }
    assert_eq!(levels, vec![73, 60]);
    for lvl in [59, 101] {
        assert!(
            browse::bases(
                &db,
                LEAGUE,
                Some(&cat),
                BaseFilter {
                    level: Some(lvl),
                    ..Default::default()
                },
                AT
            )
            .is_err()
        )
    }
    assert_eq!(
        browse::bases(
            &db,
            LEAGUE,
            Some(&cat),
            BaseFilter {
                level: Some(72),
                ..Default::default()
            },
            AT
        )?
        .rows
        .len(),
        1
    );
    let opts = pob2_optimizer::loot::Options {
        league: Some(LEAGUE.into()),
        offline: true,
        ..Default::default()
    };
    let raw = "Item Class: Two Hand Swords\nRarity: Normal\nGreatsword\n--------\nRequirements:\nLevel: 60\n--------\nItem Level: 73";
    let run = pob2_optimizer::loot::run(
        home.path(),
        &opts,
        pob2_optimizer::loot::Source::Supplied(raw.into()),
        &mut pob2_optimizer::input::WindowsHistory,
        AT,
    )?;
    assert_eq!(run.table[0].action, pob2_optimizer::loot::Action::Hold);
    let damaged = tempdir()?;
    let old = catalog::path(damaged.path());
    fs::create_dir_all(old.parent().unwrap())?;
    fs::write(&old, b"unknown")?;
    assert!(catalog::open(damaged.path()).is_err());
    catalog::index(damaged.path(), &home.path().join("input"))?;
    assert_eq!(fs::read(old)?, b"unknown");
    assert_eq!(catalog::bases(&catalog::require(damaged.path())?)?.len(), 2);
    fs::write(home.path().join("input/mods_by_base.json"), "{}")?;
    assert!(catalog::index(home.path(), &home.path().join("input")).is_err());
    assert_eq!(catalog::bases(&catalog::require(home.path())?)?.len(), 2);
    Ok(())
}
#[test]
fn samples_match_exactly_and_preserve_scope_quantity_and_age() -> Result<()> {
    let home = tempdir()?;
    seed(home.path())?;
    let cat = catalog::require(home.path())?;
    let db = storage::open(home.path(), true)?;
    let filter = BaseFilter {
        level: Some(73),
        quality: 20,
        sockets: 2,
    };
    let exact = filters::base(LEAGUE, "Greatsword", 73, 20, 2)?;
    let q = trade::buyout(&exact.url, LEAGUE)?;
    assert_eq!(
        q["filters"]["type_filters"]["filters"]["quality"]["min"],
        20
    );
    assert_eq!(
        q["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"],
        2
    );
    let sample = Observation {
        league: LEAGUE.into(),
        key: exact.key.clone(),
        url: exact.broader_url.clone().unwrap(),
        observed_at: storage::timestamp(AT - 30),
        broader: true,
        matches: Some(4),
        gold_fee: None,
        asks: vec!["ex=9".into(), "ex=11".into()],
    };
    price::record(&db, &sample, AT)?;
    let first = |filter, at| -> Result<_> {
        Ok(browse::bases(&db, LEAGUE, Some(&cat), filter, at)?
            .rows
            .remove(0))
    };
    assert_eq!(first(filter, AT)?.cells[6].text, "Broader");
    let mut clean = sample.clone();
    clean.broader = false;
    clean.url = exact.url.clone();
    clean.asks = vec!["ex=8".into()];
    price::record(&db, &clean, AT)?;
    assert_eq!(first(filter, AT)?.ex_value, Some(8.));
    assert_eq!(first(filter, AT + 900)?.cells[6].text, "Older asks");
    assert!(first(filter, AT + 86400)?.ex_value.is_none());
    for other in [
        BaseFilter {
            quality: 0,
            ..filter
        },
        BaseFilter {
            sockets: 3,
            ..filter
        },
        BaseFilter {
            level: Some(74),
            ..filter
        },
    ] {
        assert!(first(other, AT)?.ex_value.is_none())
    }
    let item = Item::parse(include_str!("../fixtures/greatsword.txt"))?;
    let drop = filters::loot(LEAGUE, &item, true)?.unwrap();
    let plain = filters::base(LEAGUE, "Greatsword", 73, 0, 0)?;
    assert_eq!(drop.base_key.as_deref(), Some(plain.key.as_str()));
    assert_ne!(drop.key, plain.key);
    price::record(
        &db,
        &Observation {
            key: drop.key.clone(),
            url: drop.url.clone(),
            ..clean.clone()
        },
        AT,
    )?;
    let paired = first(BaseFilter::default(), AT)?;
    assert_eq!(paired.ex_value, Some(8.));
    assert_eq!(paired.search.unwrap().key, plain.key);
    clean.key = plain.key;
    clean.url = plain.url;
    clean.observed_at = storage::timestamp(AT);
    price::record(&db, &clean, AT)?;
    let evidence = price::lookup(&db, LEAGUE, &item, &drop, AT)?;
    assert!(
        evidence
            .iter()
            .any(|e| e.estimate && e.source == "base_asks")
    );
    assert!(
        evidence
            .iter()
            .any(|e| !e.estimate && e.key.as_ref() == Some(&drop.key))
    );
    Ok(())
}
#[test]
fn decode_entire_index_and_reproduce_legacy_keys() -> Result<()> {
    let home = tempdir()?;
    seed(home.path())?;
    let directory = std::env::var_os("POB2_TEST_CATALOG_HOME").map(std::path::PathBuf::from);
    let cat = catalog::require(directory.as_deref().unwrap_or(home.path()))?;
    let db = storage::open(home.path(), false)?;
    let mut urls = 0;
    for table in [
        browse::bases(&db, LEAGUE, Some(&cat), BaseFilter::default(), AT)?,
        browse::uniques(&db, LEAGUE, Some(&cat), AT)?,
    ] {
        let mut ids = std::collections::BTreeSet::new();
        for row in &table.rows {
            assert!(ids.insert(&row.id), "Duplicate identity {}", row.id);
            let search = row.search.as_ref().unwrap();
            let query = trade::buyout(&search.url, LEAGUE)?;
            if let Some(b) = &search.broader_url {
                assert_eq!(
                    search.key,
                    trade::price_key(LEAGUE, &json!(["normal_base"]), &search.url, Some(b))?
                );
                assert_eq!(query["type"], row.cells[0].text);
                assert_eq!(
                    query["filters"]["type_filters"]["filters"]["ilvl"]["min"],
                    query["filters"]["type_filters"]["filters"]["ilvl"]["max"]
                );
            } else {
                assert_eq!(
                    query["name"],
                    row.cells[0].text.trim_start_matches("Foulborn ")
                );
                assert_eq!(
                    query["filters"]["type_filters"]["filters"]["rarity"]["option"],
                    "unique"
                );
            }
            for link in std::iter::once(&search.url).chain(search.broader_url.iter()) {
                let q = trade::buyout(link, LEAGUE)?;
                assert_eq!(q["status"], json!({"option":"securable"}));
                assert!(q["filters"].get("trade_filters").is_none());
                assert!(trade::buyout(link, "Wrong").is_err());
                urls += 1;
            }
        }
    }
    eprintln!("Verified {urls} offline catalog links");
    assert!(urls >= 5);
    Ok(())
}

#[test]
fn discovery_wider_optional_future_edits_and_rechecks_are_buyout_only() -> Result<()> {
    use std::collections::{BTreeMap, BTreeSet};
    use trade::links::{self, Ceiling, EvidenceState as State, Window};
    let mut slot = Window::current(LEAGUE, "boots", 65);
    slot.base = Some("Rawhide Boots".into());
    slot.rarity = Some("Rare".into());
    slot.price = Some(Ceiling {
        unit: "ex".into(),
        max: 35.,
    });
    slot.minimums = BTreeMap::from([
        ("speed".into(), 25.),
        ("cold".into(), 11.),
        ("life".into(), 80.),
    ]);
    let targets = BTreeMap::from([
        ("speed".into(), 30.),
        ("life".into(), 100.),
        ("fire".into(), 40.),
    ]);
    let removed = BTreeSet::from(["fire".into()]);
    let optional = BTreeSet::from(["life".into()]);
    let saved = trade::encode(
        LEAGUE,
        json!({"type":"Rawhide Boots","filters":{"trade_filters":{"filters":{"price":{"option":"divine","max":1}}}}}),
    )?;
    for (window, expected) in [
        (&slot, json!({"max":65})),
        (&slot.future(75)?, json!({"min":66,"max":75})),
    ] {
        let links = window.links(Some(&saved), &targets, &removed, &optional)?;
        assert!(!links.availability_checked);
        assert_eq!(links.url, links.discovery_url);
        assert_eq!(links.saved_url.as_ref(), Some(&saved));
        assert!(
            links.faster_url.is_some()
                && links.budget_url.is_some()
                && links.compromise_url.is_some()
        );
        assert_eq!(links.variants.len(), 2);
        for (role, url) in links.all() {
            let q = trade::buyout(url, LEAGUE)?;
            assert_eq!(q["status"]["option"], "securable");
            assert!(trade::buyout(url, "Other").is_err());
            if role == "saved" {
                assert_eq!(q["type"], "Rawhide Boots");
                continue;
            }
            assert_eq!(q["filters"]["req_filters"]["filters"]["lvl"], expected);
            assert!(
                q["filters"]["type_filters"]["filters"]
                    .get("ilvl")
                    .is_none()
            );
            assert_eq!(
                q["filters"]["type_filters"]["filters"]["category"]["option"],
                "armour.boots"
            );
            let stats = q["stats"][0]["filters"].as_array().unwrap();
            assert_eq!(stats.len(), if role == "compromise" { 2 } else { 3 });
            assert!(stats.iter().any(
                |r| r["id"] == "pseudo.pseudo_total_cold_resistance" && r["value"]["min"] == 11
            ));
            if role == "budget" {
                assert_eq!(
                    q["filters"]["trade_filters"]["filters"]["price"],
                    json!({"option":"exalted","max":35})
                )
            } else {
                assert!(q["filters"].get("trade_filters").is_none())
            }
        }
    }
    let links = slot.links(None, &targets, &removed, &optional)?;
    let url = links.url.as_ref().unwrap();
    let boots = Item::parse(
        "Item Class: Boots\nRarity: Rare\nTrial Step\nRawhide Boots\n--------\nItem Level: 80\nRequirements:\nLevel: 60\n--------\n25% increased Movement Speed\n+15% to Cold Resistance\n+100 to maximum Life",
    )?;
    let link = links::recheck(LEAGUE, &boots, Some(url), None, Some(AT), AT)?;
    assert_eq!(link.source, "supplied");
    assert!(!link.availability_verified);
    assert_eq!(
        links::state(LEAGUE, Some(url), Some(AT), Some(0), true, AT),
        State::NoMatches
    );
    assert_eq!(
        links::state(LEAGUE, Some(url), None, None, false, AT),
        State::Unavailable
    );
    assert_eq!(
        links::state(LEAGUE, Some(url), Some(AT - 300), Some(1), true, AT),
        State::Historical
    );
    let opaque = "https://pathofexile2.com/trade/search/poe2/Training%20Ground/opaque";
    assert_eq!(
        links::state(LEAGUE, Some(opaque), Some(AT), Some(1), true, AT),
        State::Unverified
    );
    let regenerated = links::recheck(LEAGUE, &boots, Some(opaque), None, None, AT)?;
    assert!(regenerated.recheck_reason.is_some());
    let q = trade::buyout(regenerated.url.as_ref().unwrap(), LEAGUE)?;
    assert_eq!(q["type"], "Rawhide Boots");
    assert_eq!(q["status"]["option"], "securable");
    assert!(q["filters"].get("trade_filters").is_none());
    let jobs = links::finalists(
        LEAGUE,
        [
            ("a", &link),
            ("b", &link),
            ("a", &link),
            ("old", &regenerated),
        ],
    )?;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].offers, ["a", "b"]);
    assert_eq!(
        trade::buyout(&jobs[0].url, LEAGUE)?["status"]["option"],
        "securable"
    );
    let wrong = trade::encode(LEAGUE, json!({"type":"Iron Ring"}))?;
    assert!(links::matches_item(&wrong, LEAGUE, &boots).is_err());
    let clean = Item::parse(include_str!("../fixtures/greatsword.txt"))?;
    for (quality, sockets) in [(0, 2), (20, 0), (20, 2)] {
        let strict = filters::base(LEAGUE, "Greatsword", 73, quality, sockets)?;
        assert!(links::matches_item(&strict.url, LEAGUE, &clean).is_err());
        let check = links::recheck(LEAGUE, &clean, Some(&strict.url), None, Some(AT), AT)?;
        assert_ne!(check.source, "supplied");
        trade::buyout(check.url.as_deref().unwrap(), LEAGUE)?;
    }
    let foul = filters::unique(
        LEAGUE,
        "Foulborn Headhunter",
        "Heavy Belt",
        "foulborn",
        Some(false),
    )?;
    let ordinary = Item::parse("Rarity: Unique\nHeadhunter\nHeavy Belt\nItem Level: 78")?;
    assert!(links::matches_item(&foul.url, LEAGUE, &ordinary).is_err());
    let mut unknown = boots.clone();
    unknown.requirements.level = 0;
    assert!(links::matches_item(url, LEAGUE, &unknown).is_err());
    let mut saved = trade::buyout(&saved, LEAGUE)?;
    saved["filters"]["trade_filters"]["filters"]["indexed"] = json!({"option":"1day"});
    let uncapped = trade::discovery(&trade::encode(LEAGUE, saved)?, LEAGUE)?;
    let uncapped = trade::buyout(&uncapped, LEAGUE)?;
    assert_eq!(
        uncapped["filters"]["trade_filters"]["filters"],
        json!({"indexed":{"option":"1day"}})
    );
    let edited = slot.links(Some(opaque), &targets, &removed, &optional)?;
    assert!(edited.omitted_filters.contains(&"saved_url".into()));
    assert_eq!(edited.url, links.url);
    Ok(())
}

#[test]
fn unique_asks_keep_their_own_identity_across_coverage_changes() -> Result<()> {
    use pob2_optimizer::{
        input::WindowsHistory,
        loot::{self, Options, Source},
        market::cache,
    };
    let home = tempdir()?;
    seed(home.path())?;
    let mut db = storage::open(home.path(), true)?;
    let cat = catalog::require(home.path())?;
    let review = |db: &rusqlite::Connection, s: &filters::Search, at, amount: f64| -> Result<()> {
        price::record(
            db,
            &Observation {
                league: LEAGUE.into(),
                key: s.key.clone(),
                url: s.url.clone(),
                observed_at: storage::timestamp(at),
                broader: false,
                matches: Some(4),
                gold_fee: None,
                asks: vec![format!("ex={amount}"); 3],
            },
            at,
        )?;
        Ok(())
    };
    let head = filters::unique(LEAGUE, "Headhunter", "", "", None)?;
    review(&db, &head, AT, 450.)?;
    let feed = |db: &mut rusqlite::Connection, stamp, lines| -> Result<()> {
        cache::import(
            db,
            Some(&cat),
            LEAGUE,
            &json!({
                "league":LEAGUE,"observed_at":storage::timestamp(stamp),
                "categories":{"UniqueAccessories":{"core":{"primary":"exalted"},"lines":lines}}
            }),
            stamp,
        )?;
        Ok(())
    };
    let default =
        json!({"name":"Headhunter","baseType":"Heavy Belt","primaryValue":300,"listingCount":7});
    feed(&mut db, AT + 1, json!([default]))?;
    let table = browse::uniques(&db, LEAGUE, Some(&cat), AT + 1)?;
    assert_eq!(table.rows.len(), 2);
    let known = table
        .rows
        .iter()
        .find(|r| r.ex_value == Some(300.))
        .unwrap();
    let opt = Options {
        league: Some(LEAGUE.into()),
        record: true,
        offline: true,
        ..Default::default()
    };
    let run = |at| {
        loot::run(
            home.path(),
            &opt,
            Source::Supplied("Rarity: Unique\nHeadhunter\nHeavy Belt\nItem Level: 78".into()),
            &mut WindowsHistory,
            at,
        )
    };
    assert_eq!(run(AT + 1)?.table[0].ex(AT + 1), Some(300.));
    review(&db, known.search.as_ref().unwrap(), AT + 2, 312.)?;
    let drop = run(AT + 2)?.table.remove(0);
    assert_eq!(drop.ex(AT + 2), Some(312.));
    assert!(!drop.evidence[0].direct() && drop.evidence[0].estimate);
    review(&db, drop.search.as_ref().unwrap(), AT + 3, 315.)?;
    assert_eq!(run(AT + 3)?.table[0].ex(AT + 3), Some(315.));
    let alternate = json!({"name":"Headhunter","baseType":"Heavy Belt","variant":"Alternate","primaryValue":null,"listingCount":0});
    feed(&mut db, AT + 4, json!([default, alternate]))?;
    let table = browse::uniques(&db, LEAGUE, Some(&cat), AT + 4)?;
    assert_eq!(table.rows.len(), 5);
    assert!(
        table
            .rows
            .iter()
            .any(|r| r.ex_value.is_none() && r.cells[2].text == "Alternate")
    );
    assert!(price::quote_unique(&db, LEAGUE, drop.item.as_ref().unwrap(), AT + 4)?.is_none());
    feed(
        &mut db,
        AT + 5,
        json!([{"name":"Other","baseType":"Oak Ring","primaryValue":1}]),
    )?;
    let table = browse::uniques(&db, LEAGUE, Some(&cat), AT + 5)?;
    let mut values = table
        .rows
        .iter()
        .filter(|v| v.cells[0].text == "Headhunter")
        .filter_map(|v| v.ex_value)
        .collect::<Vec<_>>();
    values.sort_by(f64::total_cmp);
    assert_eq!(values, [312., 315., 450.]);
    Ok(())
}
