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
    for name in library().bases.keys() {
        let mut item = normal(name, 82)?;
        if let Some(model) = weights::Model::for_item(&item) {
            count += 1;
            assert_eq!(item.pool().len(), model.info().tiers);
            assert!(
                item.pool()
                    .iter()
                    .all(|m| model.weight(m, false) > 0 && model.weight(m, true) > 0)
            );
        }
        if name == "Aged Tower Shield" || name == "Rough Greaves" {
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
                if name == "Rough Greaves" {
                    assert!(row.mass.is_none() && row.primary.is_none());
                } else {
                    assert!(row.primary.unwrap().tier > 0.);
                }
            }
        }
    }
    assert_eq!(count, 206);
    Ok(())
}
