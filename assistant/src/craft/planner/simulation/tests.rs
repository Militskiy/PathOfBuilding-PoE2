use crate::craft::planner::*;
use anyhow::{Context, Result};

fn request(example: &str) -> Request {
    Request {
        goals: Goals::for_example(example),
        strategy: Strategy {
            risk: true,
            ..Default::default()
        },
        resources: Resources {
            archive: true,
            league: Some(ARCHIVE_LEAGUE.into()),
            ..Default::default()
        },
        rehearsal: Some(Settings::default()),
        ..Default::default()
    }
}
fn check(item: &Item, req: &Request) -> Result<Report> {
    let d = tempfile::tempdir()?;
    analyze(d.path(), ARCHIVE_LEAGUE, item, req, &Cancel::default())
}
fn results(item: &Item, req: &Request) -> Result<Rehearsal> {
    let r = check(item, req)?;
    assert!(r.progress.used.is_empty() && r.progress.receipts.is_empty());
    assert_eq!(r.proof.status, Status::NoProof);
    r.rehearsal.context(r.rehearsal_issue.unwrap_or_default())
}

#[test]
fn one_paid_attempt_agrees_with_mass_and_never_charges_recovery_at_limit() -> Result<()> {
    let item = read_item(example("one-exalt"))?;
    let mut req = request("one-exalt");
    req.strategy.grade = Grade::Ordinary;
    req.rehearsal.as_mut().unwrap().limit = 1;
    let v = results(&item, &req)?;
    assert_eq!(v, results(&item, &req)?);
    for (m, exact, success) in [
        (&v.primary, 100. / 59675., 13),
        (v.alternate.as_ref().unwrap(), 100. / 65675., 12),
    ] {
        assert_eq!(m.success, success);
        assert!(m.interval[0] < exact && exact < m.interval[1]);
        assert_eq!(m.mean_paid_actions, 1.);
        assert_eq!(m.mean_replacements, 0.);
        assert_eq!(m.resources.len(), 1);
        assert_eq!(m.resources[EXALTED].total_bought, 10000);
        assert_eq!(m.consumed.as_ref().unwrap().mean.ex, Some(1.));
        assert_eq!(m.purchases.as_ref().unwrap().p90.div, Some(1. / 335.80616));
        assert_eq!(m.success_cost_median, None);
        assert_eq!(m.success_cost_p90, None);
    }
    Ok(())
}

#[test]
fn count_every_failure_and_never_treat_replacements_as_free() -> Result<()> {
    let item = read_item(example("sword82"))?;
    let mut req = request("sword82");
    let v = results(&item, &req)?;
    // Cross-checked with independent enumeration and sampling of the supplied tables.
    for (m, stops, swaps) in [
        (&v.primary, [1227, 1709, 7064], 579028),
        (v.alternate.as_ref().unwrap(), [1453, 1573, 6974], 616967),
    ] {
        assert_eq!(m.trials, 10000);
        assert_eq!(m.success, 0);
        assert_eq!(m.reasons.values().sum::<usize>(), m.trials);
        assert_eq!(
            [Reason::Limit, Reason::Combined, Reason::Preview].map(|s| m.reasons[&s]),
            stops
        );
        assert_eq!(m.resources[REPLACEMENT].total_used, swaps);
        assert!(m.consumed.is_none() && m.purchases.is_none());
        assert_eq!(m.unpriced, [REPLACEMENT.to_string()].into());
        assert!(m.known_consumption.mean.ex.unwrap() > 50000.);
        assert!(m.resources[ANNUL].total_used > 0);
        assert!(m.resources["Omen of Whittling"].total_used > 0);
        assert!(m.success_cost_median.is_none());
    }
    req.resources.quotes.insert(REPLACEMENT.into(), 17.);
    req.resources.cap = Some(1000.);
    req.resources.starting_ex = Some(99999.);
    let r = check(&item, &req)?;
    assert_eq!(r.starting_value.ex, Some(99999.));
    let markdown = r.markdown();
    for token in [
        "Rehearsal",
        "P90",
        "Greater Essence of Haste · T2",
        "Greater Essence of Abrasion · T3",
        "Whittling",
        "Above ilvl 35",
        "9981",
        "99999",
    ] {
        assert!(markdown.contains(token), "{token}");
    }
    assert!(r.coverage.candidates.iter().all(|c| !c.fits_requested_tier));
    let v = r.rehearsal.as_ref().unwrap();
    let m = &v.primary;
    assert_eq!(m.reasons[&Reason::Cap], 9981);
    assert!((9500..10000).contains(&m.set_aside));
    assert_eq!(m.resources[REPLACEMENT].total_used, 245482);
    assert!(m.purchases.as_ref().unwrap().maximum.ex.unwrap() <= 1000.);
    assert!((m.consumed.as_ref().unwrap().mean.ex.unwrap() - 793.14589097).abs() < 0.00001);
    assert_eq!(r.item, item);
    assert!(r.progress.receipts.is_empty());
    Ok(())
}

#[test]
fn shopping_and_reserved_materials_cover_whole_compound_operations_or_nothing() -> Result<()> {
    let item = read_item(example("one-exalt"))?;
    let mut req = request("one-exalt");
    req.strategy.grade = Grade::Ordinary;
    req.strategy.aim = Aim::Suffix;
    let omen = omen(Side::Suffix, "Exaltation");
    let resources = &mut req.resources;
    resources.quotes.insert(omen.clone(), 2.);
    resources.cap = Some(0.);
    resources.stock = one(EXALTED);
    resources.reserve = one(EXALTED);
    let stopped = results(&item, &req)?.primary;
    assert_eq!(stopped.reasons[&Reason::Cap], TRIALS);
    assert!(stopped.resources.is_empty());
    req.resources.cap = Some(2.);
    req.resources.owned_only = true;
    let stopped = results(&item, &req)?.primary;
    assert_eq!(stopped.reasons[&Reason::Stock], TRIALS);
    req.resources.owned_only = false;
    assert!(results(&item, &req)?.primary.resources.is_empty());
    req.resources.stock.insert(EXALTED.into(), 2);
    req.resources.fees.insert(omen.clone(), 17);
    req.rehearsal.as_mut().unwrap().limit = 1;
    let v = results(&item, &req)?.primary;
    assert_eq!(v.resources[&omen].total_bought, TRIALS as u64);
    assert_eq!(v.resources[EXALTED].total_bought, 0);
    assert_eq!(v.consumed.unwrap().mean.ex, Some(3.));
    assert_eq!(v.purchases.unwrap().mean.ex, Some(2.));
    assert_eq!(v.mean_gold, Some(17.));
    req.resources.excluded.insert(omen);
    assert_eq!(
        results(&item, &req)?.primary.reasons[&Reason::Excluded],
        TRIALS
    );
    Ok(())
}

#[test]
fn separate_price_scenarios_and_refuse_unknown_weights_and_unconfirmed_risk() -> Result<()> {
    let sword = read_item(example("sword82"))?;
    let mut req = request("sword82");
    req.strategy.risk = false;
    assert!(
        check(&sword, &req)?
            .rehearsal_issue
            .unwrap()
            .contains("Opt into")
    );
    req.strategy.risk = true;
    assert!(req.resources.check("Practice").is_err());
    req.resources.example = true;
    assert!(req.resources.check(ARCHIVE_LEAGUE).is_err());
    req.resources.example = false;
    req.resources.archive = false;
    req.resources.cap = Some(50.);
    let v = results(&sword, &req)?;
    assert_eq!(v.primary.reasons[&Reason::Quote], TRIALS);
    assert!(v.primary.resources.is_empty());
    let unusual = normal("Golden Shield", 82)?;
    req.goals = Goals {
        targets: vec![Goal::tier("life", 1)],
        ..Default::default()
    };
    assert!(
        check(&unusual, &req)?
            .rehearsal_issue
            .unwrap()
            .contains("weight profile")
    );
    let shield = normal("Aged Tower Shield", 82)?;
    req.resources.cap = None;
    req.rehearsal.as_mut().unwrap().limit = 1;
    let v = results(&shield, &req)?;
    assert!(v.primary.success > 0 && v.alternate.is_none());
    assert_eq!(v.primary.mean_paid_actions, 1.);
    assert_eq!(v.primary.mean_replacements, 0.);
    Ok(())
}
