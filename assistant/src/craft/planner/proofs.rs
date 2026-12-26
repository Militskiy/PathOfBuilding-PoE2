use super::*;
use crate::{market::exchange, storage};
use anyhow::Result;
const LEAGUE: &str = "Practice";
const BODY: &str = "Essence of the Body";
const GREATER: &str = "Greater Essence of the Body";
const RUNE: &str = "Desert Rune";
fn request(life: u32) -> Request {
    Request {
        goals: Goals::boots(life),
        resources: Resources::boots_example(LEAGUE),
        ..Default::default()
    }
}
fn run(item: &Item, request: &Request) -> Result<Report> {
    let dir = tempfile::tempdir()?;
    analyze(dir.path(), LEAGUE, item, request, &Cancel::default())
}
#[test]
fn prove_worst_rolls_preserve_locks_and_reprice() -> Result<()> {
    let item = read_item(example("boots"))?;
    let original = item.fingerprint();
    for (life, material, cost, low) in [(80, BODY, 6., 80.), (90, GREATER, 15., 100.)] {
        let now = std::time::Instant::now();
        let r = run(&item, &request(life))?;
        eprintln!(
            "Verified Life {life} and fire in {:.1} ms · {} states",
            now.elapsed().as_secs_f64() * 1000.,
            r.proof.visited
        );
        assert_eq!(r.proof.status, Status::Guaranteed);
        assert!(r.proof.cheapest);
        let plan = r.proof.selected.as_ref().unwrap();
        assert_eq!(plan.steps, 3);
        assert_eq!(plan.paths.len(), 1);
        assert_eq!(plan.paths[0].operations, [material, ARTIFICER, RUNE]);
        assert_eq!(
            plan.paths[0].stats[0],
            Some(Interval {
                low,
                high: low + 19.
            })
        );
        assert_eq!(plan.paths[0].stats[1], Some(Interval::point(34.)));
        assert_eq!(
            plan.worst.consumed,
            Money {
                ex: Some(cost),
                div: Some(cost / 100.)
            }
        );
        assert_eq!(plan.worst.status, Funding::Priced);
        assert_eq!(r.protected, item.affixes);
        assert_eq!(original, item.fingerprint());
    }
    let no = run(&item, &request(110))?;
    assert_eq!(no.proof.status, Status::NoProof);
    assert!(
        no.proof
            .witness
            .iter()
            .any(|w| w.contains("+100 to maximum Life")),
        "{:?}",
        no.proof.witness
    );
    let mut req = request(80);
    let unpriced = run(
        &item,
        &Request {
            resources: Default::default(),
            ..req.clone()
        },
    )?;
    assert_eq!(unpriced.proof.status, Status::Guaranteed);
    assert_eq!(
        unpriced.proof.selected.unwrap().worst.status,
        Funding::Unpriced
    );
    req.goals.targets[1].total = false;
    assert_eq!(run(&item, &req)?.proof.status, Status::Conflicting);
    req.goals = Goals::boots(80);
    req.goals.allow_sockets = false;
    assert_eq!(run(&item, &req)?.proof.status, Status::NoProof);
    req.goals.allow_sockets = true;
    req.resources.excluded.insert(ARTIFICER.into());
    assert_eq!(run(&item, &req)?.proof.status, Status::NoProof);
    let mut with = item.clone();
    with.sockets.push("empty".into());
    let p = run(&with, &req)?.proof.selected.unwrap();
    assert_eq!(p.paths[0].operations, [BODY, RUNE]);
    assert_eq!(p.worst.consumed.ex, Some(5.));
    with.sockets[0] = RUNE.into();
    assert_eq!(run(&with, &req)?.proof.selected.unwrap().steps, 1);
    with.rarity = Rarity::Rare;
    assert_eq!(run(&with, &req)?.proof.status, Status::NoProof);
    with.insert(Line::new(
        library().modifier("Rough Greaves", "IncreasedLife6")?,
        Some(vec![85.]),
    )?)?;
    assert_eq!(run(&with, &req)?.proof.status, Status::Satisfied);
    with.restrictions.push("Special state".into());
    assert_eq!(run(&with, &req)?.proof.status, Status::Incomplete);
    Ok(())
}

#[test]
fn every_observable_roll_requires_a_legal_continuation() -> Result<()> {
    let item = read_item(
        r#"{"base":"Rough Greaves","rarity":"Magic","itemLevel":73,"prefixes":{"mana":20},"suffixes":{},"socket":"empty"}"#,
    )?;
    let mut req = request(80);
    let mut fire = Goal::minimum("fire", 34.);
    fire.total = true;
    req.goals.targets = vec![fire];
    let material = "Greater Essence of Insulation";
    req.resources.quotes.insert(material.into(), 1.);
    let r = run(&item, &req)?;
    let plan = r.proof.selected.unwrap();
    assert_eq!(plan.proof.root.operation.as_deref(), Some(material));
    assert_eq!(plan.paths.len(), 5);
    assert_eq!(plan.worst.consumed.ex, Some(3.));
    assert_eq!(plan.best.consumed.ex, Some(1.));
    // Independent hand-enumeration: 31, 32, 33 need a rune. 34 and 35 do not.
    for n in 31..=35 {
        let condition = format!("+{n}% to Fire Resistance");
        assert_eq!(
            plan.proof.root.outcomes[&condition].operation.as_deref(),
            (n < 34).then_some(RUNE)
        );
    }
    let cancel = Cancel::default();
    let dir = tempfile::tempdir()?;
    let book = Book::read(dir.path(), LEAGUE, &req.resources, 0, &cancel)?;
    let valid = |c: &Certificate| replay(&item, &req, c, &book, &cancel).is_ok();
    assert!(valid(&plan.proof));
    let mut bad = plan.proof.clone();
    bad.root.outcomes.remove("+31% to Fire Resistance");
    assert!(!valid(&bad));
    let mut bad = plan.proof.clone();
    let fail = bad
        .root
        .outcomes
        .get_mut("+32% to Fire Resistance")
        .unwrap();
    fail.operation = None;
    fail.outcomes.clear();
    assert!(!valid(&bad));
    for operation in [
        "Orb of Annulment",
        "Omen of Whittling",
        "Fracturing Orb",
        "Orb of Chance",
        material,
    ] {
        let mut bad = plan.proof.clone();
        bad.root
            .outcomes
            .get_mut("+31% to Fire Resistance")
            .unwrap()
            .operation = Some(operation.into());
        assert!(!valid(&bad));
    }
    let mut wrong = plan.proof.clone();
    wrong.identity.push('a');
    assert!(!valid(&wrong));
    let mut wrong = plan.proof.clone();
    let branch = wrong
        .root
        .outcomes
        .remove("+31% to Fire Resistance")
        .unwrap();
    wrong.root.outcomes.insert("invisible roll".into(), branch);
    assert!(!valid(&wrong));
    let mut other = item.clone();
    other.quality = 1;
    assert!(replay(&other, &req, &plan.proof, &book, &cancel).is_err());
    let mut changed = req.clone();
    changed.goals.targets[0].exact = true;
    assert!(replay(&item, &changed, &plan.proof, &book, &cancel).is_err());
    let mut repriced = req.clone();
    repriced.resources.quotes.insert(RUNE.into(), 8.);
    let fresh = Book::read(dir.path(), LEAGUE, &repriced.resources, 0, &cancel)?;
    let adjusted = replay(&item, &repriced, &plan.proof, &fresh, &cancel)?;
    assert_eq!(
        adjusted
            .iter()
            .filter(|l| l.cost.shopping.ex == Some(9.))
            .count(),
        3
    );
    cancel.cancel();
    assert!(!valid(&plan.proof));
    assert!(analyze(dir.path(), LEAGUE, &item, &req, &cancel).is_err());
    Ok(())
}

#[test]
fn non_boot_essence_filters_and_reserves() -> Result<()> {
    let mut ring = normal("Iron Ring", 76)?;
    ring.rarity = Rarity::Magic;
    let mut req = request(80);
    req.goals.targets.truncate(1);
    let r = run(&ring, &req)?;
    let choice = r.proof.selected.unwrap();
    assert_eq!(choice.paths[0].operations, [BODY]);
    assert_eq!(choice.steps, 1);
    assert!(socket_effect(&ring, RUNE).is_none());
    assert!(recipe::legal(&ring, &req.goals, ARTIFICER).is_err());
    req.resources.cap = Some(0.);
    assert_eq!(
        run(&ring, &req)?.proof.selected.unwrap().worst.status,
        Funding::Over
    );
    req.resources.stock.insert(BODY.into(), 1);
    let covered = run(&ring, &req)?.proof.selected.unwrap().worst;
    assert_eq!(covered.status, Funding::Owned);
    assert_eq!(covered.shopping.ex, Some(0.));
    assert_eq!(covered.consumed.ex, Some(3.));
    req.resources.reserve.insert(BODY.into(), 1);
    req.resources.owned_only = true;
    assert_eq!(
        run(&ring, &req)?.proof.selected.unwrap().worst.status,
        Funding::Short
    );
    req.resources.owned_only = false;
    req.resources.cap = Some(0.03);
    req.resources.in_divines = true;
    assert_eq!(
        run(&ring, &req)?.proof.selected.unwrap().worst.status,
        Funding::Fits
    );
    req.resources.quotes.remove(DIVINE);
    let unpriced = run(&ring, &req)?.proof.selected.unwrap().worst;
    assert_eq!(unpriced.status, Funding::Unpriced);
    assert_eq!(unpriced.consumed.ex, Some(3.));
    assert_eq!(unpriced.consumed.div, None);
    ring.insert(Line::new(
        library().modifier("Iron Ring", "IncreasedLife2")?,
        None,
    )?)?;
    assert!(recipe::legal(&ring, &req.goals, BODY).is_err());
    assert_eq!(run(&ring, &req)?.proof.status, Status::Conflicting);
    Ok(())
}

#[test]
fn one_league_cache_buy_direction_and_age() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = storage::open(dir.path(), true)?;
    let at = 1_798_142_400;
    let names = exchange::names(None)?;
    assert!(exchange::quote(&mut db, LEAGUE, "div", &names, Some(("298", "300")), at).is_err());
    exchange::quote(&mut db, LEAGUE, "div", &names, Some(("300", "298")), at)?;
    let cancel = Cancel::default();
    let cost = |league, stamp| -> Result<Bill> {
        let b = Book::read(dir.path(), league, &Resources::default(), stamp, &cancel)?;
        Ok(b.price(&combined(&one(DIVINE), &one(EXALTED))))
    };
    assert_eq!(cost(LEAGUE, at + 1)?.consumed.ex, Some(301.));
    assert_eq!(cost("Other", at + 1)?.consumed.ex, None);
    assert!(matches!(
        cost(LEAGUE, at + 86401)?.status,
        Funding::Stale | Funding::Unpriced
    ));
    Ok(())
}

#[test]
fn patch_mismatch_stops_certification_without_migrating_the_catalog() -> Result<()> {
    let home = tempfile::tempdir()?;
    let item = read_item(example("boots"))?;
    std::fs::create_dir_all(home.path().join("v1"))?;
    let cat = rusqlite::Connection::open(crate::catalog::path(home.path()))?;
    cat.execute_batch("PRAGMA application_id=1347371570;PRAGMA user_version=1;CREATE TABLE records(kind,id,name,data);INSERT INTO records VALUES('source','repoe','next','{}')")?;
    let preview = || analyze(home.path(), LEAGUE, &item, &request(80), &Cancel::default());
    let blocked = preview()?;
    assert_eq!(blocked.proof.status, Status::Incomplete);
    assert!(blocked.proof.selected.is_none());
    assert!(blocked.warnings[0].contains("catalog changed"));
    cat.execute("UPDATE records SET name=?", [&library().version])?;
    assert_eq!(preview()?.proof.status, Status::Incomplete);
    cat.execute(
        "UPDATE records SET data=?",
        [serde_json::json!({"sha256":library().source}).to_string()],
    )?;
    assert_eq!(preview()?.proof.status, Status::Guaranteed);
    assert!(!storage::database(home.path()).exists());
    Ok(())
}

#[test]
fn single_rarity_upgrade_covers_every_outcome_and_protects_reserved_space() -> Result<()> {
    let normal = normal("Rough Greaves", 82)?;
    let dir = tempfile::tempdir()?;
    let cancel = Cancel::default();
    let mut req = Request {
        goals: Goals {
            final_rarity: Some(Rarity::Magic),
            ..Default::default()
        },
        resources: Resources {
            league: Some(LEAGUE.into()),
            quotes: [
                ("Orb of Transmutation".to_owned(), 0.05),
                ("Regal Orb".to_owned(), 0.1),
            ]
            .into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let book = Book::read(dir.path(), LEAGUE, &req.resources, 0, &cancel)?;
    let r = run(&normal, &req)?;
    let plan = r.proof.selected.as_ref().unwrap();
    assert_eq!(r.proof.status, Status::Guaranteed);
    assert_eq!(plan.steps, 1);
    assert_eq!(plan.worst.consumed.ex, Some(0.05));
    assert_eq!(r.conditions.len(), 1);
    assert!(
        !r.conditions[0].met
            && r.markdown()
                .contains("Open · Required · Final rarity · Magic")
    );
    assert_eq!(plan.paths.len(), 129);
    assert_eq!(plan.proof.root.outcomes.len(), 129);
    let mut altered = plan.proof.clone();
    altered.root.outcomes.pop_first();
    assert!(replay(&normal, &req, &altered, &book, &cancel).is_err());
    let step = r.progress.next.as_ref().unwrap();
    assert_eq!(step.choices.len(), 129);
    assert!(step.op.accepts_modifier());
    let journal = Journal::default();
    let o = Observation {
        modifier: Some(step.choices[92].id.clone()),
        confirmed: true,
        ..Default::default()
    };
    let (observed, recorded) = advance(dir.path(), &r, &journal, &o, &cancel)?;
    assert!(observed.finished && observed.progress.next.is_none());
    assert_eq!(recorded.len(), 1);
    assert_eq!(observed.item.rarity, Rarity::Magic);
    assert!(observed.conditions[0].met);
    assert_eq!(observed.item.affixes[0].modifier, *step.choices[92]);
    req.goals.free_prefixes = 1;
    let rejected = run(&normal, &req)?;
    assert_eq!(rejected.proof.status, Status::NoProof);
    assert_eq!(rejected.conditions.len(), 2);
    assert!(!rejected.conditions[1].met);
    assert!(rejected.proof.selected.is_none());
    req.goals.free_prefixes = 0;
    req.goals.targets = vec![Goal::tier("life", 1)];
    assert!(run(&normal, &req)?.proof.selected.is_none());

    let boots = read_item(example("boots"))?;
    req.goals = Goals {
        final_rarity: Some(Rarity::Rare),
        targets: vec![Goal::minimum("mana", 20.)],
        ..Default::default()
    };
    let r = run(&boots, &req)?;
    assert_eq!(r.proof.status, Status::Guaranteed);
    let plan = r.proof.selected.unwrap();
    assert_eq!(plan.proof.root.operation.as_deref(), Some("Regal Orb"));
    let roll = Roll::new(Orb::Regal, Grade::Ordinary);
    assert_eq!(plan.paths.len(), roll.pool(&boots)?.len());
    assert!(plan.paths.iter().all(|l| {
        l.finished_item.rarity == Rarity::Rare
            && boots
                .affixes
                .iter()
                .all(|line| l.finished_item.affixes.contains(line))
    }));
    Ok(())
}
