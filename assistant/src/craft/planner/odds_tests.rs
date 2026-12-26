use super::*;
use anyhow::Result;
fn check(item: &Item, query: ExaltInput) -> Result<Report> {
    let d = tempfile::tempdir()?;
    let request = Request {
        goals: if item.base == "Greatsword" {
            Goals::for_example("one-exalt")
        } else {
            Goals::default()
        },
        exalt: query,
        ..Default::default()
    };
    analyze(d.path(), "Practice", item, &request, &Cancel::default())
}
#[test]
fn the_three_probabilities_are_distinct_and_come_from_the_pool() -> Result<()> {
    let item = read_item(example("one-exalt"))?;
    let r = check(&item, Default::default())?;
    let odds = r.odds.exalt.as_ref().unwrap();
    assert_eq!(odds.side_options.len(), 9);
    for grade in 0..3 {
        let plain = &odds.side_options[grade];
        let closed = &odds.side_options[grade + 3];
        let same = &odds.side_options[grade + 6];
        assert!(closed.unavailable.is_some() && closed.primary.is_none());
        assert_eq!(plain.primary, same.primary);
        assert_eq!(same.price.lines.len(), 2);
        assert!(same.price.consumed.ex.is_none());
    }
    let evidence = odds.evidence.as_ref().unwrap();
    assert_eq!(
        (evidence.tiers, evidence.defaults, evidence.differences),
        (161, 7, 37)
    );
    for (i, (tiers, mass, family, alt)) in [
        (81, 59675, 5300, 65675),
        (46, 30675, 1300, 33675),
        (34, 22175, 300, 24425),
    ]
    .into_iter()
    .enumerate()
    {
        let row = &odds.rows[i];
        assert_eq!(row.entries.len(), tiers);
        assert!(row.entries.iter().all(|v| v.side == Side::Suffix));
        assert_eq!(
            row.mass,
            Some(Mass {
                pool: mass,
                family,
                tier: 100,
                wanted: 0
            })
        );
        assert_eq!(row.inferred.as_ref().unwrap().pool, alt);
        let rates = row.primary.as_ref().unwrap();
        assert_eq!(rates.any, family as f64 / mass as f64);
        assert_eq!(rates.tier, 100. / mass as f64);
        assert!((rates.given.unwrap() - 100. / family as f64).abs() < 1e-12);
        assert_eq!(row.alternate.as_ref().unwrap().tier, 100. / alt as f64);
        assert!(row.side_first.is_none());
        eprintln!("{} · {} rows · {}", row.roll.name(), tiers, rates.label());
    }
    let text = r.markdown();
    for token in ["0.168%", "0.326%", "0.451%", "59675", "8.881%"] {
        assert!(text.contains(token), "{token}");
    }
    Ok(())
}
#[test]
fn exclusions_edits_closed_sides_and_grade_exceptions() -> Result<()> {
    let item = read_item(example("one-exalt"))?;
    let grade =
        |options| -> Result<Vec<Odds>> { Ok(check(&item, options)?.odds.exalt.unwrap().rows) };
    let opts = ExaltInput {
        family: Some("crit".into()),
        ..Default::default()
    };
    let blocked = grade(opts)?;
    assert!(
        blocked
            .iter()
            .all(|r| r.primary.as_ref().unwrap().tier == 0.
                && r.primary.as_ref().unwrap().given.is_none()
                && r.exclusion.is_some())
    );
    let excluded = grade(ExaltInput {
        tier: Some(8),
        ..Default::default()
    })?;
    assert!(excluded[0].primary.as_ref().unwrap().tier > 0.);
    assert_eq!(excluded[2].primary.as_ref().unwrap().tier, 0.);
    let only_prefix = grade(ExaltInput {
        side: Some(Side::Prefix),
        ..Default::default()
    })?;
    assert!(
        only_prefix
            .iter()
            .all(|r| r.unavailable.is_some() && r.primary.is_none())
    );
    let speed = library().tier(&item.base, "speed", 1)?;
    let full = grade(ExaltInput {
        add: vec![speed.id.clone()],
        ..Default::default()
    })?;
    assert!(full.iter().all(|r| r.unavailable.is_some()));
    let mut less = ExaltInput {
        item_level: Some(73),
        ..Default::default()
    };
    less.remove = item.affixes.iter().map(|l| l.modifier.id.clone()).collect();
    let both = grade(less)?;
    let perfect = &both[2];
    let entries = &perfect.entries;
    assert!(perfect.exclusion.as_ref().unwrap().contains("77"));
    assert_eq!(perfect.primary.as_ref().unwrap().tier, 0.);
    assert!(perfect.side_first.is_some());
    let remaining = entries
        .iter()
        .filter(|v| v.id.starts_with("LocalLightRadiusAndAccuracy"))
        .collect::<Vec<_>>();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, "LocalLightRadiusAndAccuracy3");
    assert_eq!(item.affixes.len(), 5);
    assert!(
        check(
            &item,
            ExaltInput {
                item_level: Some(73),
                ..Default::default()
            }
        )?
        .odds
        .error
        .is_some()
    );
    let mut invalid = Roll::new(Orb::Augmentation, Grade::Perfect);
    invalid.side = Some(Side::Prefix);
    let mut magic = item.clone();
    magic.affixes.truncate(1);
    magic.rarity = Rarity::Magic;
    assert!(invalid.pool(&magic).is_err());
    Ok(())
}
#[test]
fn weights_require_a_complete_patch_profile_and_verify_every_entry() -> Result<()> {
    let mut count = 0;
    let mut classes = std::collections::BTreeSet::new();
    for name in library().bases.keys() {
        let mut item = normal(name, 82)?;
        if let Some(model) = weights::Model::for_item(&item) {
            count += 1;
            item.check_ready()?;
            classes.insert(item.spec.class.clone());
            assert_eq!(item.pool().len(), model.info().tiers);
            assert!(
                item.pool()
                    .iter()
                    .all(|m| model.weight(m, false) > 0 && model.weight(m, true) > 0)
            );
        }
        if name == "Aged Tower Shield" || name == "Golden Shield" {
            item.rarity = Rarity::Rare;
            let report = check(
                &item,
                ExaltInput {
                    family: Some("life".into()),
                    tier: Some(2),
                    ..Default::default()
                },
            )?;
            let comparison = report.odds.exalt.unwrap();
            for row in comparison.rows {
                assert!(!row.entries.is_empty());
                if name == "Golden Shield" {
                    assert!(row.mass.is_none() && row.primary.is_none());
                } else {
                    assert!(row.primary.unwrap().tier > 0.);
                }
            }
        }
    }
    assert_eq!((count, classes.len()), (1622, 26));
    Ok(())
}

/// Independent enumeration of the dated source tables at item level 82.
/// Include the special lower-level family fallback when applying each floor.
#[test]
fn multiple_armour_and_jewellery_pools_are_complete_and_sourced() -> Result<()> {
    for (name, totals, family) in [
        ("Rough Greaves", [113550, 62050, 36450], [9000, 4000, 2000]),
        ("Iron Ring", [166200, 81700, 56250], [8000, 3000, 1000]),
    ] {
        let mut item = normal(name, 82)?;
        item.rarity = Rarity::Rare;
        let view = check(
            &item,
            ExaltInput {
                family: Some("life".into()),
                tier: Some(1),
                ..Default::default()
            },
        )?
        .odds
        .exalt
        .unwrap();
        for (i, row) in view.rows.iter().enumerate() {
            let mass = row.mass.as_ref().unwrap();
            assert_eq!(
                (mass.pool, mass.family, mass.tier),
                (totals[i], family[i], 1000)
            );
            assert!(
                row.entries
                    .iter()
                    .all(|v| v.provenance.is_some() && v.weight.unwrap() > 1)
            );
            assert!(row.alternate.is_none());
        }
        let info = view.evidence.unwrap();
        if name == "Rough Greaves" {
            assert_eq!((info.overrides, info.patch_adjustments), (0, 0));
            assert!(info.overrides_url.is_none());
        } else {
            assert_eq!((info.overrides, info.patch_adjustments), (5, 31));
            assert!(info.overrides_url.is_some());
        }
    }
    for name in [
        "Trarthan Cannon",
        "Golden Greaves",
        "[DNT-UNUSED] Venerable Defender",
    ] {
        let item = normal(name, 82)?;
        assert!(weights::Model::for_item(&item).is_none());
        if name.starts_with("[DNT") {
            assert!(item.check_ready().is_err())
        }
    }
    Ok(())
}

/// Fixed modifier-count implicits apply to the rarity's own base limits. Do
/// not infer natural tiers or denominators from the usual three-and-three split.
#[test]
fn capacity_changes_follow_the_base_in_import_and_rolls() -> Result<()> {
    use Side::{Prefix, Suffix};
    for (name, magic, rare) in [
        ("Dusk Ring", [2, 0], [4, 2]),
        ("Gloam Amulet", [0, 2], [2, 4]),
        ("Penumbra Ring", [3, 0], [5, 1]),
        ("Tenebrous Ring", [0, 3], [1, 5]),
        ("Twisted Amulet", [0, 1], [2, 3]),
        ("Distorted Amulet", [1, 0], [3, 2]),
    ] {
        let mut item = normal(name, 82)?;
        assert!(item.full());
        assert_eq!(
            [Prefix, Suffix].map(|s| item.capacity_at(Rarity::Magic, s)),
            magic
        );
        assert_eq!(
            [Prefix, Suffix].map(|s| item.capacity_at(Rarity::Rare, s)),
            rare
        );
        let side = if magic[0] > 0 { Prefix } else { Suffix };
        let other = if side == Prefix { Suffix } else { Prefix };
        let transmute = Roll::new(Orb::Transmutation, Grade::Ordinary);
        let pool = transmute.pool(&item)?;
        assert!(pool.iter().all(|m| m.side == side));
        item.rarity = Rarity::Magic;
        item.insert(Line::new(pool[0], None)?)?;
        let augment = Roll::new(Orb::Augmentation, Grade::Ordinary);
        while !item.full() {
            let pool = augment.pool(&item)?;
            assert!(pool.iter().all(|m| m.side == side));
            item.insert(Line::new(pool[0], None)?)?;
        }
        assert!(augment.pool(&item).is_err());
        assert!(
            Roll::new(Orb::Regal, Grade::Ordinary)
                .pool(&item)?
                .iter()
                .any(|m| m.side == other)
        );
        item.rarity = Rarity::Rare;
        let mut orb = Roll::new(Orb::Exalted, Grade::Ordinary);
        while item.open(side) > 0 {
            let m = orb
                .pool(&item)?
                .into_iter()
                .find(|m| m.side == side)
                .unwrap();
            item.insert(Line::new(m, None)?)?;
        }
        let copy = read_item(&item.as_json()?)?;
        assert_eq!(copy.count(side), item.count(side));
        assert!(orb.pool(&copy)?.iter().all(|m| m.side == other));
        orb.side = Some(side);
        assert!(orb.pool(&copy).is_err());
        let mut reserved = Goals::default();
        match side {
            Prefix => reserved.free_prefixes = 1,
            Suffix => reserved.free_suffixes = 1,
        }
        assert!(!reserved.conflicts(&copy).is_empty());
    }
    for name in [
        "Lament Amulet",
        "Absent Amulet",
        "Portent Amulet",
        "Grasping Mail",
        "Runefather's Grasping Mail",
    ] {
        let item = normal(name, 82)?;
        assert!(item.check_ready().is_err() && weights::Model::for_item(&item).is_none());
        let r = check(&item, ExaltInput::default())?;
        assert!(r.proof.selected.is_none() && r.progress.next.is_none() && !r.warnings.is_empty());
    }
    Ok(())
}
