use super::exchange::{self, CHAOS, DIV, EX, HISTORY, Names};
use crate::{price, storage};
use anyhow::Result;
use serde_json::{Value, json};
use tempfile::tempdir;
const LEAGUE: &str = "Training Ground";
const HOUR: i64 = 1_798_020_000 / 3600 * 3600;
const ORE: &str = "Metadata/Items/Currency/TrialOre";
fn names() -> Names {
    let mut names = exchange::names(None).unwrap();
    names.insert(ORE.into(), "Trial Ore".into());
    names
}
fn digest(hour: i64) -> Value {
    json!({"next_change_id":hour,"markets":[
        {"league":LEAGUE,"market_pair":[DIV,EX],"volume_traded":{(DIV):10,(EX):3000},"lowest_ratio":{(DIV):2,(EX):630},"highest_ratio":{(EX):275,(DIV):1}},
        {"league":LEAGUE,"market_pair":[EX,CHAOS],"volume_traded":{(EX):10,(CHAOS):2}},
        {"league":LEAGUE,"market_pair":[ORE,CHAOS],"volume_traded":{(ORE):8,(CHAOS):2}},
        {"league":LEAGUE,"market_pair":["Quiet",EX],"volume_traded":{"Quiet":0,(EX):0}},
        {"league":"Other","market_pair":[EX,DIV],"volume_traded":{(EX):1000,(DIV):1}}
    ]})
}
fn overview() -> Value {
    json!({"core":{"primary":"divine","rates":{"exalted":303}},
        "items":[{"id":"mirror","name":"Mirror of Kalandra"},{"id":"divine","name":"Divine Orb"}],
        "lines":[{"id":"mirror","primaryValue":"10.5"},{"id":"divine","primaryValue":1}]})
}
#[test]
fn hour_uses_volume_and_same_hour_bridge_and_keeps_distinct_fallbacks() -> Result<()> {
    let home = tempdir()?;
    let db = storage::open(home.path(), true)?;
    let names = names();
    let data = digest(HOUR);
    let at = HOUR + 100;
    let hourly = exchange::hourly(LEAGUE, &data, HOUR, at, &names)?;
    exchange::replace(&db, LEAGUE, HISTORY, &hourly)?;
    let fallback = exchange::overview(&overview(), LEAGUE, "Currency", at)?;
    exchange::replace(&db, LEAGUE, "Currency", &fallback)?;
    let book = exchange::book(&db, LEAGUE, &names, at)?;
    let div = &book["div"];
    assert_eq!(
        (
            div.ex_value,
            div.low,
            div.high,
            div.buy,
            div.sell,
            div.volume
        ),
        (Some(300.), Some(275.), Some(315.), None, None, Some(10))
    );
    assert_eq!(div.fallback.as_ref().unwrap().ex_value, Some(303.));
    assert_eq!(book["mirror"].ex_value, Some(3181.5));
    assert_eq!(book["trial-ore"].via.as_deref(), Some("chaos"));
    assert_eq!(book["trial-ore"].ex_value, Some(1.25));
    assert!(book["quiet"].ex_value.is_none());
    assert_eq!(
        exchange::direct_rates(LEAGUE, &data, "div", at)?["rates"]["ex"],
        (1_f64 / 300.).to_string()
    );
    assert!(exchange::hourly(LEAGUE, &data, HOUR, HOUR - 1, &names).is_err());
    assert!(exchange::hourly(LEAGUE, &data, HOUR - 3600, at, &names).is_err());
    let mut invalid = data.clone();
    invalid["markets"][0]["volume_traded"][EX] = json!(-1);
    assert!(exchange::hourly(LEAGUE, &invalid, HOUR, at, &names).is_err());
    assert!(price::rate(&db, "Other", "div", at)?.is_none());
    assert_eq!(price::rate(&db, LEAGUE, "div", at)?.unwrap().ex, 300.);
    assert_eq!(
        price::rate(&db, LEAGUE, "div", HOUR + 86400)?.unwrap().ex,
        303.
    );
    assert!(price::rate(&db, LEAGUE, "div", at + 86400)?.is_none());
    let table = super::browse::currencies(&db, LEAGUE, None, at + 86400)?;
    let row = table.rows.iter().find(|r| r.id == "div").unwrap();
    let data = super::browse::value(row)?;
    assert!(data["ex_value"].is_null() && row.ex_value.is_none());
    assert_eq!(data["status"], "expired");
    assert_eq!(data["observed_ex_value"], 300.);
    let markdown = table.markdown();
    assert!(markdown.contains("300 Ex · GGG") && markdown.contains("Fallback · 303 Ex"));
    Ok(())
}
#[test]
fn two_sided_overrides_are_explicit_reversible_and_cannot_invert_units() -> Result<()> {
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let names = names();
    for bad in [
        ("320", "330"),
        ("inf", "1"),
        ("300/0", "10"),
        ("5/20/3", "2"),
        ("0.3", "-1"),
    ] {
        assert!(exchange::quote(&mut db, LEAGUE, "div", &names, Some(bad), HOUR).is_err());
    }
    let at = HOUR + 90;
    let row = exchange::quote(&mut db, LEAGUE, "div", &names, Some(("660/2", "320")), at)?;
    assert_eq!(
        (row.buy, row.sell, row.ex_value),
        (Some(330.), Some(320.), Some(325.))
    );
    let trades = exchange::hourly(LEAGUE, &digest(HOUR), HOUR, at, &names)?;
    exchange::replace(&db, LEAGUE, HISTORY, &trades)?;
    assert_eq!(price::rate(&db, LEAGUE, "div", at)?.unwrap().ex, 325.);
    assert_eq!(
        exchange::book(&db, LEAGUE, &names, at)?["div"]
            .automatic
            .as_ref()
            .unwrap()
            .ex_value,
        Some(300.)
    );
    assert!(price::rate(&db, LEAGUE, "div", at + 86400)?.is_none());
    let table = super::browse::currencies(&db, LEAGUE, None, at + 86400)?;
    let row = table.rows.iter().find(|r| r.id == "div").unwrap();
    let data = super::browse::value(row)?;
    assert!(data["ex_value"].is_null() && row.ex_value.is_none());
    assert_eq!(data["status"], "expired");
    assert_eq!(data["observed_ex_value"], 300.);
    let markdown = table.markdown();
    assert!(
        markdown.contains("Manual override expired") && !markdown.contains("Fallback · 303 Ex")
    );
    let auto = exchange::quote(&mut db, LEAGUE, "div", &names, None, at + 100)?;
    assert_eq!(auto.ex_value, Some(300.));
    assert_eq!(auto.observed, Some(HOUR));
    assert_eq!(price::rate(&db, LEAGUE, "div", at + 101)?.unwrap().ex, 300.);
    assert!(exchange::quote(&mut db, LEAGUE, "ex", &names, Some(("1", "1")), at).is_err());
    Ok(())
}

use super::{
    cache,
    http::{Feed, Response, Transport, UNIQUES},
    unique,
};
use chrono::{Local, TimeZone};
use std::collections::BTreeMap;
use std::sync::{Arc, Barrier, Mutex};

enum Mode {
    Initial,
    Conditional,
    OtherTag,
    Wildcard,
    Fail,
    Partial,
    Limit,
    Quiet,
    Block(Arc<Barrier>),
}
struct Fake {
    mode: Mode,
    requests: Mutex<Vec<(Feed, Option<String>)>>,
}
impl Fake {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            requests: Mutex::new(vec![]),
        }
    }
    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}
fn unique_feed(category: &str) -> Value {
    let mut list = vec![
        json!({"name":format!("Trial {category}"),"baseType":"Oak Ring","primaryValue":0.1,"listingCount":5}),
    ];
    if category == "UniqueAccessories" {
        list.push(
            json!({"name":"Headhunter","baseType":"Heavy Belt","primaryValue":1,"listingCount":9}),
        );
    }
    json!({"core":{"primary":"divine","rates":{"exalted":295}},"lines":list})
}
impl Transport for Fake {
    fn request(&self, feed: Feed, league: &str, etag: Option<&str>) -> Result<Response> {
        self.requests
            .lock()
            .unwrap()
            .push((feed, etag.map(str::to_owned)));
        let mut headers = BTreeMap::from([
            ("etag".into(), "\"snapshot\"".into()),
            ("cache-control".into(), "public, max-age=600".into()),
        ]);
        if let Mode::Block(barrier) = &self.mode
            && matches!(feed, Feed::Hour(_))
        {
            barrier.wait();
            barrier.wait();
        }
        let status = match self.mode {
            Mode::Fail => 503,
            Mode::Partial
                if matches!(feed, Feed::Hour(_) | Feed::Category("UniqueAccessories")) =>
            {
                503
            }
            Mode::Limit if matches!(feed, Feed::Category(_)) => {
                headers.insert("retry-after".into(), "60".into());
                429
            }
            Mode::OtherTag if etag.is_some() => {
                headers.insert("etag".into(), "\"other\"".into());
                304
            }
            Mode::Wildcard => {
                headers.insert("etag".into(), "*".into());
                200
            }
            Mode::Conditional if etag.is_some() => 304,
            _ => 200,
        };
        let mut data = match feed {
            Feed::Hour(end) => digest(end),
            Feed::Category(category) if UNIQUES.contains(&category) => unique_feed(category),
            Feed::Category(_) => overview(),
            Feed::Scout => {
                json!([{"BaseItemTypeId":DIV,"RelativePrice":600},{"BaseItemTypeId":EX,"RelativePrice":2},{"BaseItemTypeId":CHAOS,"RelativePrice":10}])
            }
        };
        if let Mode::Quiet = self.mode
            && feed == Feed::Hour(HOUR)
        {
            data["markets"][2]["volume_traded"] = json!({(ORE):0,(CHAOS):0})
        }
        if league != LEAGUE
            && let Some(list) = data["markets"].as_array_mut()
        {
            for v in list.iter_mut() {
                if v["league"] == LEAGUE {
                    v["league"] = json!(league)
                }
            }
        }
        Ok(Response {
            status,
            headers,
            bytes: if status == 200 {
                serde_json::to_vec(&data)?
            } else {
                vec![]
            },
        })
    }
}
#[test]
fn daily_uses_local_day_last_success_conditional_and_retry_after_failure() -> Result<()> {
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let first = Local
        .with_ymd_and_hms(2026, 1, 7, 23, 30, 0)
        .single()
        .unwrap()
        .timestamp();
    let next = first + 3600;
    let initial = Fake::new(Mode::Initial);
    assert!(!cache::update(&mut db, None, &initial, LEAGUE, true, first)?.refreshed);
    assert_eq!(initial.count(), 0);
    let ok = cache::update(&mut db, None, &initial, LEAGUE, false, first)?;
    assert!(ok.refreshed && !ok.partial && ok.stamp.enabled);
    assert_eq!(initial.count(), 24);
    let today = cache::stamp(&db, LEAGUE, next)?;
    assert!(today.eligible && today.due && !today.stale);
    let first_day = cache::stamp(&db, LEAGUE, first + 25 * 3600)?;
    assert!(first_day.stale && first_day.eligible && first_day.partial);
    assert!(!today.partial);
    let fail = Fake::new(Mode::Fail);
    let bad = cache::update(&mut db, None, &fail, LEAGUE, true, next)?;
    assert!(bad.partial && !bad.refreshed && !bad.stamp.eligible);
    assert_eq!(bad.stamp.observed, Some(first));
    assert_eq!(bad.stamp.refreshed_local, ok.stamp.refreshed_local);
    assert_eq!(bad.categories["UniqueAccessories"].checked, Some(first));
    assert!(!cache::update(&mut db, None, &fail, LEAGUE, true, next + 1)?.refreshed);
    assert_eq!(fail.count(), 24);
    let coverage = cache::coverage(&db, LEAGUE)?;
    assert_eq!(coverage["Currency"].etag.as_deref(), Some("\"snapshot\""));
    assert_eq!(fail.requests.lock().unwrap()[0].1, None);
    let retry = cache::update(&mut db, None, &initial, LEAGUE, false, next + 2)?;
    assert!(retry.refreshed && !retry.partial && retry.stamp.last_error.is_none());
    let conditional = Fake::new(Mode::Conditional);
    let cached = cache::update(&mut db, None, &conditional, LEAGUE, false, next + 300)?;
    assert!(!cached.refreshed);
    assert_eq!(conditional.count(), 0);
    let rechecked = cache::update(&mut db, None, &conditional, LEAGUE, false, next + 630)?;
    assert!(rechecked.refreshed && !rechecked.partial);
    assert_eq!(rechecked.downloaded, 0);
    assert_eq!(conditional.count(), 23);
    assert_eq!(rechecked.categories["Currency"].checked, Some(next + 630));
    assert_eq!(rechecked.categories["Currency"].downloaded, Some(next + 2));
    assert_eq!(
        unique::read(&db, LEAGUE, "head", next + 630)?[0].observed,
        next + 630
    );
    let unchanged = cache::update(
        &mut db,
        None,
        &Fake::new(Mode::OtherTag),
        LEAGUE,
        false,
        next + 1300,
    )?;
    assert_eq!(unchanged.categories["Currency"].checked, Some(next + 630));
    assert!(unchanged.categories["Currency"].etag.is_none());
    assert!(unchanged.partial);
    let star = cache::update(
        &mut db,
        None,
        &Fake::new(Mode::Wildcard),
        LEAGUE,
        false,
        next + 1310,
    )?;
    assert!(star.categories["Currency"].etag.is_none());
    Ok(())
}
#[test]
fn partial_refresh_and_throttle_preserve_individual_hours_and_categories() -> Result<()> {
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let good = cache::update(
        &mut db,
        None,
        &Fake::new(Mode::Initial),
        LEAGUE,
        false,
        HOUR,
    )?;
    let later = HOUR + 25 * 3600;
    let failed = cache::update(
        &mut db,
        None,
        &Fake::new(Mode::Partial),
        LEAGUE,
        false,
        later,
    )?;
    assert!(
        failed.refreshed
            && failed.partial
            && failed.stamp.partial
            && failed.stamp.last_error.is_some()
    );
    assert_eq!(failed.exchange_hour, good.exchange_hour);
    assert_eq!(failed.categories["UniqueArmours"].checked, Some(later));
    assert_eq!(failed.categories["UniqueAccessories"].checked, Some(HOUR));
    let old = unique::read(&db, LEAGUE, "head", later)?;
    assert!(old[0].stale && old[0].ex_value.is_none());
    assert_eq!(price::rate(&db, LEAGUE, "div", later)?.unwrap().ex, 303.);
    let busy = Fake::new(Mode::Limit);
    cache::update(&mut db, None, &busy, LEAGUE, false, later + 3600)?;
    assert_eq!(busy.count(), 2);
    let retry = Fake::new(Mode::Initial);
    cache::update(&mut db, None, &retry, LEAGUE, false, later + 3620)?;
    assert_eq!(retry.count(), 0);
    let ok = cache::update(&mut db, None, &retry, LEAGUE, false, later + 3661)?;
    assert!(!ok.partial);
    assert_eq!(retry.count(), 23);
    Ok(())
}
#[test]
fn concurrent_refresh_has_one_owner_and_allows_ui_writes_during_fetch() -> Result<()> {
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let barrier = Arc::new(Barrier::new(2));
    let wait = barrier.clone();
    let path = home.path().to_owned();
    let handle = std::thread::spawn(move || -> Result<_> {
        let mut own = storage::open(&path, true)?;
        cache::update(
            &mut own,
            None,
            &Fake::new(Mode::Block(wait)),
            LEAGUE,
            false,
            HOUR,
        )
    });
    barrier.wait();
    let second = Fake::new(Mode::Initial);
    let active = cache::update(&mut db, None, &second, LEAGUE, false, HOUR + 1);
    let write = storage::save(&db, "ui", &json!(1));
    barrier.wait();
    assert!(active?.stamp.refreshing);
    assert!(handle.join().unwrap()?.refreshed);
    assert_eq!(second.count(), 0);
    write?;
    Ok(())
}
#[test]
fn old_hour_keeps_original_end_and_offline_snapshots_do_not_enable_refresh() -> Result<()> {
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let input = json!({"league":LEAGUE,"observed_at":storage::timestamp(HOUR+50),"hour":digest(HOUR),"categories":{"Currency":overview()}});
    let status = cache::import(&mut db, None, LEAGUE, &input, HOUR + 100)?;
    assert!(
        status.partial
            && !status.stamp.enabled
            && !cache::stamp(&db, LEAGUE, HOUR + 108000)?.eligible
    );
    assert!(cache::import(&mut db, None, "Wrong", &input, HOUR + 100).is_err());
    let other = tempdir()?;
    let mut fresh = storage::open(other.path(), true)?;
    let quiet = Fake::new(Mode::Quiet);
    cache::update(&mut fresh, None, &quiet, LEAGUE, false, HOUR)?;
    let book = exchange::book(&fresh, LEAGUE, &names(), HOUR)?;
    let ore = book
        .values()
        .find(|r| r.item_id.as_deref() == Some(ORE) && r.ex_value.is_some())
        .unwrap();
    assert_eq!(
        (ore.observed, ore.ex_value),
        (Some(HOUR - 3600), Some(1.25))
    );
    assert_eq!(quiet.count(), 25);
    Ok(())
}

#[test]
fn reference_rates_keep_a_coherent_snapshot_on_failure_and_are_offline_reusable() -> Result<()> {
    use super::scout;
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let source = Fake::new(Mode::Initial);
    let first = scout::update(&mut db, Some(&source), LEAGUE, "ex", HOUR)?;
    assert_eq!(first.rates["div"], 300.);
    let second = scout::update(&mut db, Some(&source), LEAGUE, "div", HOUR + 300)?;
    assert_eq!(second.rates["ex"], 1. / 300.);
    assert_eq!(source.count(), 1);
    let fail = Fake::new(Mode::Fail);
    let result = scout::update(&mut db, Some(&fail), LEAGUE, "chaos", HOUR + 1000)?;
    assert_eq!(result.status, "fallback");
    assert_eq!(result.rates_at, first.rates_at);
    let stale = scout::update(&mut db, None, LEAGUE, "ex", HOUR + 90000)?;
    assert!(stale.rates_stale);
    assert!(scout::update(&mut db, None, "Wrong", "ex", HOUR + 90000).is_err());
    assert!(scout::parse(&json!([{"BaseItemTypeId":EX,"RelativePrice":1},{"BaseItemTypeId":EX,"RelativePrice":2}])).is_err());
    Ok(())
}
#[test]
fn conflicting_overviews_cannot_convert_and_sales_cannot_value_a_drop() -> Result<()> {
    use price::Rate;
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    for (n, v) in [(1, 290.), (2, 340.)] {
        price::save_rate(
            &db,
            LEAGUE,
            &Rate {
                unit: "div".into(),
                ex: v,
                observed: HOUR,
                source: format!("overview · test {n}"),
                route: "Div → Ex".into(),
            },
        )?;
    }
    assert!(price::rate(&db, LEAGUE, "div", HOUR)?.is_none());
    let mut data = json!({"league":LEAGUE,"source":"Player","observed_at":storage::timestamp(HOUR),"unit":"ex","items":[
        {"name":"Trial Band","base":"Iron Ring","variant":"default","value":35,"kind":"ask"},
        {"name":"Trial Band","base":"Iron Ring","variant":"default","value":125,"kind":"confirmed_sale"}]});
    assert!(unique::import(&mut db, LEAGUE, &data, HOUR).is_err());
    assert!(unique::read(&db, LEAGUE, "", HOUR)?.is_empty());
    data["items"][1]["confirmed"] = json!(true);
    assert_eq!(unique::import(&mut db, LEAGUE, &data, HOUR)?, 2);
    assert_eq!(unique::import(&mut db, LEAGUE, &data, HOUR)?, 0);
    let item = crate::item::Item::parse("Rarity: Unique\nTrial Band\nIron Ring\nItem Level: 80")?;
    assert!(price::quote_unique(&db, LEAGUE, &item, HOUR)?.is_none());
    Ok(())
}

#[test]
fn one_recorded_intent_never_in_private_preview_read_only_offline_or_no_prices() -> Result<()> {
    use crate::{
        input::WindowsHistory,
        loot::{self, Options, Source},
    };
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let mock = Fake::new(Mode::Initial);
    cache::update(&mut db, None, &mock, LEAGUE, false, HOUR)?;
    let now = HOUR + 86400;
    let input = Source::Supplied(include_str!("../../fixtures/greatsword.txt").into());
    let mut opt = Options {
        league: Some(LEAGUE.into()),
        record: true,
        ..Default::default()
    };
    let run = loot::run(home.path(), &opt, input, &mut WindowsHistory, now)?;
    assert!(cache::Daily::pending(home.path(), &opt, &run)?.is_some());
    for deny in [
        Options {
            offline: true,
            ..opt.clone()
        },
        Options {
            no_prices: true,
            ..opt.clone()
        },
        Options {
            private: true,
            ..opt.clone()
        },
        Options {
            read_only: true,
            ..opt.clone()
        },
        Options {
            record: false,
            ..opt.clone()
        },
    ] {
        assert!(cache::Daily::pending(home.path(), &deny, &run)?.is_none());
    }
    opt.record = false;
    let preview = loot::run(
        home.path(),
        &opt,
        Source::Recent(20),
        &mut WindowsHistory,
        now,
    )?;
    assert!(cache::Daily::pending(home.path(), &opt, &preview)?.is_none());
    assert_eq!(mock.count(), 24);
    Ok(())
}
#[test]
fn league_valuation_stack_and_full_list_rank_survive_each_letter_and_reset() -> Result<()> {
    use super::browse;
    use crate::{
        input::WindowsHistory,
        loot::{self, Options, Source},
        report::Selection,
        trade,
    };
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    cache::update(
        &mut db,
        None,
        &Fake::new(Mode::Initial),
        LEAGUE,
        false,
        HOUR,
    )?;
    let rows = json!({"league":LEAGUE,"source":"Training","observed_at":storage::timestamp(HOUR),"unit":"ex","items":[
        {"name":"Trial Runner","base":"Iron Ring","variant":"default","value":100},
        {"name":"Alpha","base":"Ring","variant":"default","value":300.0000007},
        {"name":"Gamma","base":"Ring","variant":"default","value":300.0000008},
        {"name":"Mystery","base":"Ring","variant":"default","unit":"other","value":950000}]});
    unique::import(&mut db, LEAGUE, &rows, HOUR)?;
    let table = browse::uniques(&db, LEAGUE, None, HOUR)?;
    let mut selection = Selection::default();
    let order = selection.order(&table);
    assert_eq!(table.rows[order[0]].cells[0].text, "Gamma");
    assert_eq!(table.rows[order[2]].cells[0].text, "Headhunter");
    let winner = &table.rows[order[2]];
    assert_eq!(winner.ex_value, Some(300.));
    assert_eq!(winner.original[0].unit, "div");
    assert_eq!(winner.original[0].median, 1.);
    for n in 1..="Headhunter".len() {
        selection.page = 3;
        selection.filter("Headhunter"[..n].to_string());
        assert_eq!(selection.page, 0);
        let matches = selection.order(&table);
        assert!(matches.contains(&order[2]));
        assert_eq!(table.rows[order[2]].rank, Some(3));
    }
    assert_eq!(selection.order(&table).len(), 1);
    selection.filter("Headhunter Heavy".into());
    assert_eq!(selection.order(&table).len(), 1);
    selection.filter("".into());
    for desc in [true, false] {
        selection.sort = Some((3, desc));
        assert_eq!(
            table.rows[*selection.order(&table).last().unwrap()].cells[0].text,
            "Mystery"
        );
    }
    for row in &table.rows {
        let url = &row.search.as_ref().unwrap().url;
        let q = trade::buyout(url, LEAGUE)?;
        assert_eq!(q["name"], row.cells[0].text);
        assert_eq!(q["type"], row.cells[1].text);
        assert!(q["filters"].get("trade_filters").is_none());
        assert_eq!(q["status"]["option"], "securable");
    }
    let input=Source::Supplied(json!(["Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 4/10",
        "Rarity: Unique\nHeadhunter\nHeavy Belt\nItem Level: 78"]).to_string());
    let opt = Options {
        league: Some(LEAGUE.into()),
        offline: true,
        ..Default::default()
    };
    let run = loot::run(home.path(), &opt, input, &mut WindowsHistory, HOUR)?;
    assert_eq!(run.table.len(), 2);
    assert_eq!(run.table[0].ex(HOUR), Some(1200.));
    assert_eq!(run.table[1].ex(HOUR), Some(300.));
    assert!(run.standout.is_none());
    Ok(())
}

#[test]
fn exchange_and_conversion_choose_same_estimate_after_partial_refresh() -> Result<()> {
    let home = tempdir()?;
    let db = storage::open(home.path(), true)?;
    let names = names();
    let at = HOUR + 100;
    let check = |value| -> Result<()> {
        assert_eq!(price::rate(&db, LEAGUE, "div", at)?.unwrap().ex, value);
        assert_eq!(
            exchange::book(&db, LEAGUE, &names, at)?["div"].ex_value,
            Some(value)
        );
        Ok(())
    };
    let mut scout = exchange::Instrument::unpriced("div", "Divine Orb", "POE2 Scout");
    scout.observe("POE2 Scout", "estimate", at);
    scout.ex_value = Some(311.);
    exchange::replace(&db, LEAGUE, "POE2 Scout", &[scout])?;
    check(311.)?;
    let reference = |category: &str, ex| {
        price::save_rate(
            &db,
            LEAGUE,
            &price::Rate {
                unit: "div".into(),
                ex,
                source: format!("overview · {category}"),
                route: "Div → Ex".into(),
                observed: HOUR,
            },
        )
    };
    reference("UniqueAccessories", 294.)?;
    check(294.)?;
    reference("UniqueWeapons", 295.)?;
    check(311.)?;
    for (category, ex, stamp) in [
        ("Runes", 301., at),
        ("Abyss", 302., at),
        ("Currency", 303., HOUR),
    ] {
        let mut data = overview();
        data["core"]["rates"]["exalted"] = json!(ex);
        let rows = exchange::overview(&data, LEAGUE, category, stamp)?;
        exchange::replace(&db, LEAGUE, category, &rows)?;
        check(ex)?;
    }
    Ok(())
}

#[test]
fn dated_subsets_merge_and_preserve_unconverted_stack_denominations() -> Result<()> {
    use crate::{
        input::WindowsHistory,
        loot::{self, Options, Source},
    };
    let home = tempdir()?;
    let mut db = storage::open(home.path(), true)?;
    let saved = |id: &str, name: &str, stamp, each: f64| {
        json!({
            "source":"poe.ninja","league":LEAGUE,"observed_at":storage::timestamp(stamp),
            "core":{"primary":"divine"},
            "items":[{"id":"divine","name":"Divine Orb"},{"id":"quiet","name":"Quiet Token"},{"id":id,"name":name}],
            "lines":[{"id":id,"primaryValue":each}]
        })
    };
    let chaos = saved("chaos", "Chaos Orb", HOUR + 30, 0.02);
    let ore = saved("trial-ore", "Trial Ore", HOUR, 0.5);
    cache::import_overview(&mut db, LEAGUE, &chaos, HOUR + 40)?;
    cache::import_overview(&mut db, LEAGUE, &ore, HOUR + 40)?;
    assert!(
        cache::import_overview(
            &mut db,
            LEAGUE,
            &saved("chaos", "Chaos Orb", HOUR, 1.),
            HOUR + 40
        )
        .is_err()
    );
    let opts = Options {
        league: Some(LEAGUE.into()),
        offline: true,
        ..Default::default()
    };
    let stack = Source::Supplied(
        "Item Class: Stackable Currency\nRarity: Currency\nChaos Orb\n--------\nStack Size: 2/20"
            .into(),
    );
    let run = loot::run(home.path(), &opts, stack, &mut WindowsHistory, HOUR + 40)?;
    let e = run.table[0].value(HOUR + 40).unwrap();
    assert_eq!(e.ex_value, None);
    assert_eq!(e.bands[0].unit, "div");
    assert_eq!(e.bands[0].median, 0.04);
    exchange::quote(
        &mut db,
        LEAGUE,
        "div",
        &names(),
        Some(("330", "320")),
        HOUR + 50,
    )?;
    let updated = loot::reprice(home.path(), &run, &opts, HOUR + 60)?;
    assert_eq!(updated.table[0].ex(HOUR + 60), Some(13.));
    let book = exchange::book(&db, LEAGUE, &names(), HOUR + 60)?;
    assert_eq!(book["trial-ore"].ex_value, Some(162.5));
    assert_eq!(book["chaos"].ex_value, Some(6.5));
    assert!(book["quiet-token"].ex_value.is_none());
    assert_eq!(
        price::rate(&db, LEAGUE, "chaos", HOUR + 60)?.unwrap().ex,
        6.5
    );
    let raw = crate::trade::filters::base(LEAGUE, "Greatsword", 73, 0, 0)?;
    let ask = price::Observation {
        league: LEAGUE.into(),
        key: raw.key,
        url: raw.url,
        observed_at: storage::timestamp(HOUR + 60),
        broader: false,
        matches: Some(4),
        gold_fee: None,
        asks: vec![
            "ex=1".into(),
            "div=1".into(),
            "div=1".into(),
            "div=1".into(),
        ],
    };
    let mut evidence = ask.validate(HOUR + 60)?;
    evidence.convert(&db, LEAGUE, HOUR + 60)?;
    assert_eq!(evidence.ex_value, Some(325.));
    assert_eq!(evidence.bands.len(), 2);
    Ok(())
}
