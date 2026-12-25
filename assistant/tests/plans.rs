use anyhow::Result;
use pob2_optimizer::{
    analysis,
    build::{self, Layout},
    engine::DEMO,
    money::{self, Amounts},
    plans::{
        self, Plan,
        budget::{Source, Terms},
        filters,
        offers::{self, Change},
        queue,
    },
    purchases,
    runes::Book,
    snapshots::{self, Selection, Snapshot},
    stash, storage, trade,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const L: &str = "Practice";
const AT: i64 = 1_798_142_400;
const RING: &str = include_str!("../fixtures/ring.txt");
fn setup(db: &mut Connection) -> Result<(Snapshot, Plan)> {
    let xml = build::variant(DEMO, &Default::default(), None, Some(65))?;
    let p = snapshots::local(L, "Tracker", None, &xml, None)?;
    let s = snapshots::commit(db, &p, None, &Selection::default().ticket(), AT)?.snapshot;
    let mut plan = Plan::owned(&s, vec!["Ring 1".into(), "Ring 2".into(), "Boots".into()])?;
    plan.budget = serde_json::from_value(
        json!({"unit":"ex","convert":false,"balances":{"ex":30},"cap":20,"reserve":{"ex":5}}),
    )?;
    let book = Book::offline();
    let report = analysis::analyze(db, &s, &book, &Default::default(), None, AT)?;
    filters::initialize(db, &s, &mut plan, &report, &book, Some(75), AT)?;
    Ok((s, plan))
}
fn basket(v: &str) -> Amounts {
    money::quoted(&[v.into()]).unwrap()
}
fn ask(url: Option<&str>, clock: i64) -> Change {
    Change {
        raw: Some(RING.replace("Item Level:", "Requires: Level 20\nItem Level:")),
        price: basket("ex=2"),
        slots: vec![],
        observed: clock,
        url: url.map(str::to_owned),
        update: false,
    }
}
#[test]
fn reserves_native_exchange_and_missing_balances_use_exact_amounts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let mut terms: Terms = serde_json::from_value(
        json!({"unit":"ex","balances":{"ex":"0.3","div":1},
        "reserve":{"ex":"0.1"},"rates":{"div":300},"rates_at":storage::timestamp(AT-86401),"convert":false}),
    )?;
    let b = terms.resolve(&db, L, AT)?;
    assert!(b.stale);
    assert_eq!(
        b.check(&basket("ex=0.2"))?.remaining,
        Some(money::parse("300")?)
    );
    assert_eq!(
        b.check(&basket("ex=0.2000000001")).unwrap_err().reason,
        "insufficient balance"
    );
    assert_eq!(b.ceiling(), money::parse("0.2")?);
    terms.convert = true;
    terms.cap = Some(money::parse("20")?);
    let b = terms.resolve(&db, L, AT)?;
    assert_eq!(b.check(&basket("ex=10"))?.exchange_needed, basket("ex=9.8"));
    assert_eq!(b.check(&basket("ex=21")).unwrap_err().reason, "over cap");
    assert_eq!(
        b.check(&basket("chaos=1")).unwrap_err().reason,
        "missing conversion rate"
    );
    terms.balances = Source::Named("stash".into());
    assert!(terms.resolve(&db, L, AT).is_err());
    terms.reserve.clear();
    let unknown = terms.resolve(&db, L, AT)?;
    assert_eq!(unknown.unconfirmed, ["div", "ex"]);
    assert!(unknown.check(&basket("ex=1")).is_err());
    stash::correct(
        &mut db,
        L,
        "Currency",
        &stash::counts(&["ex=3".into(), "div=0".into(), "artificer=5".into()])?,
        AT,
    )?;
    let b = terms.resolve(&db, L, AT)?;
    assert!(b.unconfirmed.is_empty() && !b.left.contains_key("artificer"));
    let reduced = b.after_materials(&stash::counts(&["ex=2".into()])?)?;
    assert_eq!(
        reduced.check(&basket("ex=2")).unwrap_err().reason,
        "over budget"
    );
    assert_eq!(
        b.check(&basket("ex=2"))?.remaining,
        Some(money::parse("1")?)
    );
    Ok(())
}

#[test]
fn duplicate_ring_searches_optional_edits_and_disjoint_levels() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let (s, mut plan) = setup(&mut db)?;
    let budget = plan.budget.resolve(&db, L, AT)?;
    let searches = filters::searches(&s, &plan, &budget)?;
    for (period, _, w) in searches.all() {
        for (role, u) in w.links.all() {
            let q = trade::buyout(u, L)?;
            let limits = &q["filters"]["req_filters"]["filters"]["lvl"];
            assert_eq!(limits["max"], if period == "current" { 65 } else { 75 });
            if period == "future" {
                assert_eq!(limits["min"], 66);
            }
            if !matches!(role, "budget" | "compromise") {
                assert!(q["filters"].get("trade_filters").is_none());
            }
            assert!(trade::buyout(u, "Other").is_err());
        }
    }
    let q = queue::build(&plan, &searches, AT, false, &BTreeSet::new())?;
    assert!(q["counts"]["duplicates"].as_u64().unwrap() >= 2);
    let shared = q["ready"]
        .as_array()
        .unwrap()
        .iter()
        .find(|job| job["targets"].as_array().unwrap().len() == 2)
        .unwrap();
    let url = shared["url"].as_str().unwrap();
    queue::observe(&mut plan, &searches, url, 2, AT, AT)?;
    let cached = queue::build(&plan, &searches, AT + 299, false, &BTreeSet::new())?;
    assert_eq!(cached["counts"]["cached"], 1);
    assert!(cached["counts"]["skipped"].as_u64().unwrap() > 0);
    assert_eq!(
        queue::build(&plan, &searches, AT + 300, false, &BTreeSet::new())?["counts"]["cached"],
        0
    );
    assert!(queue::observe(&mut plan, &searches, url, 40, AT, AT + 300).is_err());
    let layout = Layout::from_xml(&s.current_xml()?)?;
    let patch = json!({"Ring 1":{"minimums":{"life":42,"strength":null},"max_price":12,"base":"Iron Ring","rarity":"Rare"}});
    plan.assisted.patch(&plan.slots, &layout, L, &patch)?;
    let updated = filters::searches(&s, &plan, &budget)?;
    let search = &updated.current["Ring 1"];
    assert_eq!(search.window.minimums.get("life"), Some(&42.));
    assert_ne!(search.links.url, updated.current["Ring 2"].links.url);
    for (_, u) in search.links.all() {
        let q = trade::buyout(u, L)?;
        assert_eq!(q["type"], "Iron Ring");
        assert!(
            q["stats"][0]["filters"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["value"]["min"] == 42)
        );
    }
    for invalid in [
        json!({"Ring 1":{"category":"gloves"}}),
        json!({"Ring 2":{"url":"https://example.test/"}}),
        json!({"Ring 1":{"minimums":{"life":-1}}}),
        json!({"Ring 1":{"extra":0}}),
    ] {
        assert!(
            plan.assisted
                .patch(&plan.slots, &layout, L, &invalid)
                .is_err()
        );
    }
    Ok(())
}
#[test]
fn an_empty_review_never_revives_an_old_ask_and_purchase_survives_withdrawal() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let (s, mut plan) = setup(&mut db)?;
    let searches = filters::searches(&s, &plan, &plan.budget.resolve(&db, L, AT)?)?;
    let url = searches.current["Ring 1"].links.url.as_deref().unwrap();
    let report = plan.edit(&s, "band", Some(ask(Some(url), AT)), AT)?;
    assert_eq!(report["slots"], json!(["Ring 1", "Ring 2"]));
    assert!(
        plan.edit(&s, "another", Some(ask(Some(url), AT)), AT)
            .is_err()
    );
    let finals = BTreeSet::from([
        ("Ring 1".into(), "band".into()),
        ("Ring 2".into(), "band".into()),
    ]);
    let q = queue::build(&plan, &searches, AT, false, &finals)?;
    assert_eq!(q["counts"]["recheck"], 1);
    assert_eq!(q["recheck"][0]["offers"].as_array().unwrap().len(), 2);
    assert_eq!(q["cached"][0]["observation"]["matches"], Value::Null);
    queue::observe(&mut plan, &searches, url, 0, AT + 2, AT + 2)?;
    assert!(plan.listings[0].issue(L, true).is_some());
    let expired = queue::build(&plan, &searches, AT + 600, false, &finals)?;
    assert_eq!(expired["counts"]["cached"], 0);
    assert_eq!(expired["counts"]["recheck"], 0);
    let mut change = ask(Some(url), AT + 1);
    change.update = true;
    change.raw = None;
    assert!(
        plan.edit(&s, "band", Some(change.clone()), AT + 600)
            .is_err()
    );
    change.observed = AT + 601;
    change.price = basket("ex=3");
    plan.edit(&s, "band", Some(change), AT + 601)?;
    assert!(plan.listings[0].issue(L, true).is_none());
    assert_eq!(plan.listings[0].ask_history[0].price, Some(basket("ex=2")));
    assert!(
        !plan.links(&s, &[], AT + 601)?["band"]["availability_verified"]
            .as_bool()
            .unwrap()
    );
    plans::save(&mut db, &s, "rings", &plan, false, AT + 602)?;
    let mut plan = plans::get(&db, &s, "rings")?;
    let receipt = offers::purchase(
        &mut db,
        &s,
        "rings",
        "band",
        &basket("ex=2.5"),
        None,
        AT + 603,
    )?;
    assert_eq!(receipt["ask"], json!({"ex":"3"}));
    assert_eq!(receipt["paid"], json!({"ex":"2.5"}));
    assert!(plan.exclude_paid(&db, &s, AT + 604)?.0.listings.is_empty());
    let stale = plan.clone();
    plan.edit(&s, "band", None, AT + 604)?;
    plans::save(&mut db, &s, "rings", &plan, false, AT + 604)?;
    assert!(plans::save(&mut db, &s, "rings", &stale, false, AT + 605).is_err());
    assert!(
        plan.edit(&s, "band", Some(ask(Some(url), AT + 605)), AT + 605)
            .is_err()
    );
    assert!(plans::get(&db, &s, "rings")?.listings.is_empty());
    assert_eq!(purchases::receipts(&db, &s, AT + 606)?.len(), 1);
    Ok(())
}
#[test]
fn imported_time_and_unpriced_items_stay_unverified() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = storage::open(temp.path(), true)?;
    let (s, _) = setup(&mut db)?;
    let input = json!({"league":L,"slots":["Ring 1"],"budget":{"unit":"ex","balances":{"ex":5}},
        "listings":[{"id":"free?","slots":["Ring 1"],"item":RING,"price":null}],
        "market_checks":{"fabricated":{"matches":1,"observed_at":storage::timestamp(AT)}}});
    let plan = Plan::import(input.clone(), &s, AT)?;
    assert!(plan.market_checks.is_empty() && plan.listings[0].observed().is_none());
    assert_eq!(plan.links(&s, &[], AT)?["free?"]["time_unknown"], true);
    let mut wrong = input.clone();
    wrong["listings"][0]["trade_status"] = json!({"option":"online"});
    assert!(Plan::import(wrong, &s, AT).is_err());
    let mut bad = input;
    bad["listings"][0]["trade_url"] =
        json!("https://pathofexile2.com/trade/search/poe2/Practice/opaque");
    assert!(Plan::import(bad, &s, AT).is_err());
    Ok(())
}
