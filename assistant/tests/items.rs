use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use flate2::{Compression, write::GzEncoder};
use pob2_optimizer::{
    input::*,
    item::*,
    score::*,
    storage,
    trade::{self, filters},
};
use serde_json::json;
use std::io::Write;
const SWORD: &str = include_str!("../fixtures/greatsword.txt");
const RING: &str = include_str!("../fixtures/ring.txt");

#[test]
fn protections_and_socket_counts() {
    let raw = "Item Class: Boots\nRarity: Rare\nTrial Step\nRawhide Boots\n--------\nQuality: +19% (augmented)\nSockets: S S\nRune: Iron Rune\nRequires: Level 65, 78 (augmented) Dex, 80 Str\nItem Level: 72\nImplicits: 2\n{rune}+23% to Cold Resistance\n+7 to maximum Life (implicit)\n--------\n{ Prefix Modifier (Tier: 1) }\n30(20-30)% increased Movement Speed\n{ Suffix Modifier (Tier: 2) }\n+8% to all Elemental Resistances";
    let i = Item::parse(raw).unwrap();
    assert_eq!(
        (
            i.requirements.level,
            i.requirements.dexterity,
            i.requirements.strength
        ),
        (65, 78, 80)
    );
    assert_eq!(i.sockets.count, Some(2));
    assert!(i.salvage() && i.sockets.occupied);
    assert_eq!(i.quality, 19);
    assert_eq!(i.openings.total, Some(4));
    let clean = without_sockets(raw);
    assert!(clean.contains("Implicits: 1\n+7"));
    assert!(!clean.contains("Rune:") && !clean.contains("{rune}"));
    assert_eq!(i.stat("cold"), 8.);
    assert_eq!(i.stat("life"), 7.);
    assert_eq!(i.stat("speed"), 30.);
    assert_eq!(
        grade(&i, &DEFAULTS).points,
        grade(&Item::parse(&clean).unwrap(), &DEFAULTS).points
    );
    assert_eq!(
        rolled_line("{range:0.5}+(10-30) to maximum Life"),
        "+20 to maximum Life"
    );
    assert_eq!(
        rolled_line("+75(50-80) to maximum Life"),
        "+75 to maximum Life"
    );
    assert_eq!(
        values("Adds 2 to 9 Physical Damage").unwrap()["flat_physical"],
        5.5
    );
    assert!(values("Gain 5 Life per enemy killed").unwrap().is_empty());
}
#[test]
fn typed_inputs_and_thresholds() {
    let ring = Item::parse(RING).unwrap();
    let g = grade(&ring, &DEFAULTS);
    assert_eq!(g.points, Some(7.44));
    assert_eq!(g.band, "dump");
    assert_eq!(slots(&ring.kind), ["Ring 1", "Ring 2", "Ring 3"]);
    let tmp = tempfile::tempdir().unwrap();
    let mut db = storage::open(tmp.path(), true).unwrap();
    storage::edit_rules(
        &mut db,
        "ring",
        Edit {
            keep: Some(7.44),
            dump_below: Some(2.),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        storage::edit_rules(
            &mut db,
            "ring",
            Edit {
                keep: Some(1.),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert_eq!(grade(&ring, &storage::rules(&db).unwrap()).band, "keep");
    let file = Batch::supplied(&format!("{RING}\n{SWORD}")).unwrap();
    assert_eq!(file.entries.len(), 2);
    for bad in [
        "x@example.org",
        "Rarity: Rare\nsome personal text",
        "Rarity: Rare\nX\n--------\nItem Level: 73",
    ] {
        assert!(Entry::parse(bad, true).is_none())
    }
    assert!(quantity("1,2").is_err());
    assert_eq!(quantity("2,564").unwrap(), 2564);
    let u = Item::parse(
        "Rarity: UNIQUE\nTrial\nIron Ring\nVariant: First\nVariant: Second\nSelected Variant: 2",
    )
    .unwrap();
    assert_eq!(u.variant.as_deref(), Some("Second"));
    assert!(grade(&u, &DEFAULTS).points.is_none());
}
#[test]
fn queries_are_precise_and_verifiable() {
    let name = "Practice + Étude";
    let i = Item::parse(SWORD).unwrap();
    let s = filters::loot(name, &i, true).unwrap().unwrap();
    let q = trade::buyout(&s.url, name).unwrap();
    assert_eq!(q["type"], "Greatsword");
    assert_eq!(
        q["filters"]["type_filters"]["filters"]["ilvl"],
        json!({"min":73,"max":73})
    );
    assert_eq!(
        trade::buyout(s.broader_url.as_ref().unwrap(), name).unwrap()["filters"]["type_filters"]["filters"]
            ["ilvl"],
        json!({"min":73})
    );
    assert_eq!(
        trade::scope(name, &s.key, &s.url, false).unwrap(),
        "matching"
    );
    assert!(trade::scope(name, &s.key, &s.url, true).is_err());
    let ring = Item::parse(&format!(
        "{RING}\n+25% to Cold Resistance\n+23% to Fire Resistance"
    ))
    .unwrap();
    let r = filters::loot(name, &ring, true).unwrap().unwrap();
    let q = trade::buyout(&r.url, name).unwrap();
    assert_eq!(
        q["filters"]["type_filters"]["filters"]["category"]["option"],
        "accessory.ring"
    );
    assert_eq!(
        q["stats"][0]["filters"][0],
        json!({"id":"pseudo.pseudo_total_elemental_resistance","value":{"min":43}})
    );
    assert!(q.get("type").is_none());
    assert_eq!(
        trade::buyout(r.exact_url.as_ref().unwrap(), name).unwrap()["type"],
        "Iron Ring"
    );
    assert!(q["filters"].get("trade_filters").is_none());
    assert!(trade::buyout(&r.url, "Other").is_err());
    assert!(
        trade::buyout(
            &r.url
                .replace("pathofexile2.com", "pathofexile2.com.example"),
            name
        )
        .is_err()
    );
    assert!(trade::buyout(&r.url.replace("https:", "http:"), name).is_err());
    assert!(trade::buyout(&format!("{}?q=x", r.url), name).is_err());
}
fn custom(raw: &str, tail: &[u8]) -> String {
    let mut z = GzEncoder::new(vec![], Compression::fast());
    z.write_all(raw.as_bytes()).unwrap();
    let mut v = z.finish().unwrap();
    v.extend(tail);
    format!(
        "https://pathofexile2.com/trade/search/poe2/Practice/{}",
        URL_SAFE_NO_PAD.encode(v)
    )
}
#[test]
fn reject_ambiguous_searches() {
    let status = r#"{"status":{"option":"securable"}}"#;
    let manual = custom(r#"{"status":{"option":"available"}}"#, &[]);
    for link in [
        "https://".into(),
        manual.clone(),
        custom(r#"{"status":{"option":"any","option":"securable"}}"#, &[]),
        custom(status, &[0]),
        custom(&format!("{status}{}", " ".repeat(20000)), &[]),
        custom(r#"{"query":{},"status":{"option":"securable"}}"#, &[]),
        "https://pathofexile2.com/trade/search/poe2/Practice/opaque".to_owned(),
    ] {
        assert!(trade::buyout(&link, "Practice").is_err());
    }
    assert!(trade::buyout(&trade::discovery(&manual, "Practice").unwrap(), "Practice").is_ok());
    let capped = trade::encode(
        "Practice",
        json!({"filters":{"trade_filters":{"filters":{"price":{"max":1,"option":"exalted"}}}}}),
    )
    .unwrap();
    let removed =
        trade::buyout(&trade::discovery(&capped, "Practice").unwrap(), "Practice").unwrap();
    assert!(removed.get("filters").is_none());
}

#[test]
fn credible_history_and_jewel_limits() {
    assert!(
        Entry::parse(
            "Rarity: Normal\nMeeting notes\n--------\nItem Level: 73\npersonal@example.test",
            true
        )
        .is_none()
    );
    assert!(
        Entry::parse(
            "Rarity: Normal\nMeeting notes\n--------\nItem Level: 73",
            true
        )
        .is_none()
    );
    let i=Item::parse("Item Class: Jewels\nRarity: Rare\nTrial Star\nRuby\n--------\nItem Level: 73\n4% increased Attack Speed").unwrap();
    assert_eq!(i.kind, "jewel");
    assert_eq!(i.openings.total, Some(3));
    assert_eq!(grade(&i, &DEFAULTS).points, Some(20.));
}
