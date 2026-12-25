use anyhow::Result;
use image::{Rgb, RgbImage};
use pob2_optimizer::{
    input::{Batch, Entry},
    stash::{self, vision},
    storage,
};
use serde_json::json;
const L: &str = "Practice";
const RING: &str = include_str!("../fixtures/ring.txt");
const EX: &str =
    "Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 7/20";
#[test]
fn explicit_selection_is_atomic_deduplicated_and_league_bound() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = storage::open(dir.path(), true)?;
    let copies = json!([RING, RING, EX, "other", EX.replace('7', "17")]);
    let stage = |db: &mut rusqlite::Connection, tab| {
        stash::stage(
            db,
            L,
            tab,
            "file",
            Batch::supplied(&copies.to_string())?,
            Default::default(),
            10,
        )
    };
    let first = stage(&mut db, "Test")?;
    let id = first.batch.unwrap();
    assert_eq!(first.packet(false)["duplicates"], 1);
    assert_eq!(first.packet(false)["skipped"], 1);
    assert!(
        stash::review(&db, L, id)?.packet(false)["pending"][0]
            .get("raw")
            .is_none()
    );
    assert!(
        stash::review(&db, L, id)?.packet(true)["pending"][0]["raw"]
            .as_str()
            .unwrap()
            .contains("Trial Band")
    );
    assert!(stash::accept(&mut db, "Other", id, Some(&[1, 2]), 20).is_err());
    assert!(stash::accept(&mut db, L, id, Some(&[1, 1]), 20).is_err());
    assert!(stash::accept(&mut db, L, id, Some(&[0]), 20).is_err());
    assert!(stash::accept(&mut db, L, id, None, 20).is_err());
    assert!(stash::owned(&db, L, None)?.is_empty());
    assert!(stash::wallet(&db, L, None, false)?.balances.is_empty());
    let saved = stash::accept(&mut db, L, id, Some(&[1, 3]), 20)?;
    assert_eq!(saved.added.len(), 1);
    assert_eq!(saved.currency_changes["ex"], (None, 17));
    assert!(stash::accept(&mut db, L, id, None, 20).is_err());
    let second = stage(&mut db, "test")?;
    let repeat = stash::accept(&mut db, L, second.batch.unwrap(), Some(&[1, 3]), 21)?;
    assert!(repeat.added.is_empty() && repeat.currency_changes.is_empty());
    assert_eq!(repeat.existing, saved.added);
    let view = stash::list(
        &db,
        L,
        Some("TEST"),
        "trial",
        stash::Details {
            raw: false,
            scores: true,
            at: 22,
            catalog: None,
        },
    )?;
    assert!(view["items"][0].get("substats").is_some());
    assert_eq!(view["batches"], json!([]));
    let third = stage(&mut db, "Overflow")?;
    stash::accept(&mut db, L, third.batch.unwrap(), Some(&[1, 2]), 23)?;
    assert_eq!(stash::owned(&db, L, None)?.len(), 2);
    assert_eq!(stash::wallet(&db, L, None, false)?.balances["ex"], 24);
    assert_eq!(
        stash::wallet(&db, L, Some("TEST"), false)?.balances["ex"],
        17
    );
    assert!(stash::wallet(&db, "Other", None, true)?.balances.is_empty());
    assert!(stash::remove(&db, "Other", saved.added[0]).is_err());
    stash::remove(&db, L, saved.added[0])?;
    assert_eq!(stash::owned(&db, L, None)?.len(), 1);
    Ok(())
}
#[test]
fn missing_is_distinct_from_zero_and_corrections_are_absolute() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = storage::open(dir.path(), true)?;
    let unknown = Batch {
        entries: vec![Entry::Currency {
            code: "div".into(),
            quantity: None,
        }],
        ..Default::default()
    };
    let id = stash::stage(&mut db, L, "Cash", "image", unknown, Default::default(), 10)?
        .batch
        .unwrap();
    assert!(stash::accept(&mut db, L, id, None, 11).is_err());
    stash::discard(&db, L, id)?;
    assert!(
        !stash::wallet(&db, L, None, true)?
            .balances
            .contains_key("div")
    );
    assert!(stash::counts(&["div=1".into(), "Divine Orb=2".into()]).is_err());
    assert!(stash::counts(&["ex=1,0".into()]).is_err());
    stash::correct(
        &mut db,
        L,
        "Cash",
        &stash::counts(&["ex=1,050".into(), "div=0".into()])?,
        12,
    )?;
    let delta = stash::correct(&mut db, L, "Cash", &stash::counts(&["ex=250".into()])?, 13)?;
    assert_eq!(delta["ex"], (Some(1050), 250));
    let view = stash::wallet(&db, L, None, true)?;
    assert_eq!(view.balances["ex"], 250);
    assert_eq!(view.balances["div"], 0);
    assert_eq!(view.records.len(), 3);
    assert_eq!(stash::wallet(&db, L, None, false)?.records.len(), 2);
    Ok(())
}

#[test]
fn text_keeps_labeled_counts_and_item_blocks_only() {
    let lines = format!("Exalted 0rb x 45\n2 Divine Orb\n99\npersonal@example.test\n{RING}")
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let b = vision::text_entries(&lines);
    assert_eq!(b.entries.len(), 3);
    assert_eq!(
        b.entries[0],
        Entry::Currency {
            code: "ex".into(),
            quantity: Some(45)
        }
    );
    assert_eq!(
        b.entries[1],
        Entry::Currency {
            code: "div".into(),
            quantity: Some(2)
        }
    );
    assert!(
        matches!(&b.entries[2],Entry::Item{item,..} if item.name=="Trial Band"&&!item.raw.contains("personal"))
    );
}

fn one(image: &mut RgbImage, x: u32, y: u32) {
    for i in 0..4 {
        for j in 0..13 {
            if i >= 2 || j < 2 {
                image.put_pixel(x + i, y + j, Rgb([255; 3]));
            }
        }
    }
}
#[test]
fn supplied_image_crop_stages_known_slots_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let mut image = RgbImage::new(900, 980);
    let path = home.join("sample.png");
    for (x, y) in [(74, 438), (191, 799)] {
        one(&mut image, 10 + x - 27, 8 + y - 27);
    }
    image.save(&path)?;
    assert!(vision::scan(home, &path, "auto", Some(&[0, 0, u32::MAX, 123])).is_err());
    assert!(vision::scan(home, &path, "runes", None).is_err());
    let (b, r) = vision::scan(home, &path, "auto", Some(&[10, 8, 867, 962]))?;
    assert_eq!(r.layout.as_deref(), Some("currency"));
    assert_eq!(r.uncertain.len(), 1);
    assert_eq!(r.uncertain[0]["center"], json!([191, 799]));
    assert_eq!(r.positions[&0].0, [74, 438]);
    let mut db = storage::open(home, true)?;
    let saved = stash::stage(&mut db, L, "Currency", "image", b, r, 20)?;
    assert_eq!(saved.packet(false)["pending"][0]["code"], "ex");
    assert!(stash::wallet(&db, L, None, false)?.balances.is_empty());
    stash::accept(&mut db, L, saved.batch.unwrap(), None, 22)?;
    assert_eq!(stash::wallet(&db, L, None, false)?.balances["ex"], 1);
    for (w, h, x, y, code) in [
        (856, 856, 62, 130, "lesser-desert-rune"),
        (832, 884, 71, 99, "lesser-essence-of-the-body"),
    ] {
        let mut tab = RgbImage::new(w, h);
        let inset = if w == 856 { 32 } else { 28 };
        one(&mut tab, x - inset + 3, y - inset + 3);
        one(&mut tab, x - inset + 9, y - inset + 3);
        tab.save(&path)?;
        assert_eq!(
            vision::scan(home, &path, "auto", None)?.0.entries,
            vec![Entry::Currency {
                code: code.into(),
                quantity: Some(11)
            }]
        );
    }
    Ok(())
}

#[test]
fn unicode_tab_corrections_use_one_identity_for_history_ownership_and_totals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = storage::open(dir.path(), true)?;
    for (a, b) in [("Валюта", "валюта"), ("Straße", "STRASSE")] {
        stash::correct(&mut db, L, a, &[("ex".into(), 20)].into(), 1)?;
        let change = stash::correct(&mut db, L, b, &[("ex".into(), 3)].into(), 2)?;
        assert_eq!(change["ex"], (Some(20), 3));
        assert_eq!(stash::wallet(&db, L, Some(a), true)?.records.len(), 2);
        for tab in [a, b] {
            let p = stash::stage(
                &mut db,
                L,
                tab,
                "file",
                Batch::supplied(RING)?,
                Default::default(),
                3,
            )?;
            stash::accept(&mut db, L, p.batch.unwrap(), None, 4)?;
        }
        assert_eq!(stash::owned(&db, L, Some(a))?.len(), 1);
    }
    assert_eq!(stash::wallet(&db, L, None, false)?.balances["ex"], 6);
    Ok(())
}

#[test]
fn damaged_trailing_digit_is_unknown_instead_of_one() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut image = RgbImage::new(867, 962);
    one(&mut image, 74 - 27, 438 - 27);
    for y in 411..420 {
        for x in 53..56 {
            image.put_pixel(x, y, Rgb([255; 3]));
        }
    }
    let file = dir.path().join("damaged.png");
    image.save(&file)?;
    let (b, r) = vision::scan(dir.path(), &file, "currency", None)?;
    assert!(b.entries.is_empty());
    assert!(r.uncertain.iter().any(|v| v["center"] == json!([74, 438])));
    Ok(())
}
