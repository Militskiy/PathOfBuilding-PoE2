//! Synthetic egui rendering. No visible window, clipboard request or network.
use super::*;
use crate::{item::Item, price, trade::filters};
use std::path::Path;
const PRACTICE: &str = "Conquerors of Wraeclast";
const RING: &str = include_str!("../../fixtures/ring.txt");
const SWORD: &str = include_str!("../../fixtures/greatsword.txt");
const AT: i64 = 1_798_142_400;
fn fixture(ctx: &Context, home: &Path) -> Assistant {
    let mut app = Assistant::empty(ctx, home.into());
    app.league = PRACTICE.to_owned();
    app.leagues.push(PRACTICE.to_owned());
    let items=vec![
        "Item Class: Body Armours\nRarity: Rare\nAshen Mantle\nSilk Robe\n--------\nItem Level: 78\n+135 to maximum Life\n+32% to Cold Resistance\n+57 to maximum Energy Shield\n+35 to Spirit".to_string(),
        "Item Class: Rings\nRarity: Unique\nOath of Dusk\nIron Ring\n--------\nItem Level: 77\n+50 to Strength".to_string(),
        SWORD.to_string(),RING.replace("Trial Band","Ruin Loop").replace("+19","+97"),
        "Item Class: Boots\nRarity: Rare\nSorrow Tread\nRawhide Boots\n--------\nItem Level: 77\nQuality: +17%\nSockets: S\n25% increased Movement Speed\n+17 to maximum Life".to_string(),
        "Item Class: Gloves\nRarity: Rare\nDread Wrap\nSilk Gloves\n--------\nItem Level: 77\n+14 to maximum Life".to_string(),
        "Item Class: Body Armours\nRarity: Normal\nTarnished Mail\n--------\nItem Level: 35".to_string()];
    let db = storage::open(home, true).unwrap();
    let search = filters::loot(PRACTICE, &Item::parse(&items[0]).unwrap(), true)
        .unwrap()
        .unwrap();
    price::record(
        &db,
        &Observation {
            league: PRACTICE.into(),
            key: search.key,
            url: search.url,
            observed_at: storage::timestamp(AT - 120),
            broader: false,
            matches: Some(6),
            gold_fee: None,
            asks: vec!["div=11".into(), "div=12".into(), "div=14".into()],
        },
        AT,
    )
    .unwrap();
    price::save_rate(
        &db,
        PRACTICE,
        &price::Rate {
            unit: "div".into(),
            ex: 300.,
            observed: AT - 3600,
            source: "Fixture".into(),
            route: "div to ex".into(),
        },
    )
    .unwrap();
    db.execute("INSERT INTO estimates VALUES(?,'Oath of Dusk','Iron Ring','default',0,'estimate','Fixture',?,'div',2,9)",rusqlite::params![PRACTICE,AT-300]).unwrap();
    let result = loot::run(
        home,
        &Options {
            league: Some(PRACTICE.into()),
            record: true,
            offline: true,
            prefer: loot::Prefer::Shards,
            ..Default::default()
        },
        Source::Supplied(serde_json::to_string(&items).unwrap()),
        &mut WindowsHistory,
        AT,
    )
    .unwrap();
    assert_eq!(result.table.len(), 7);
    app.table = Table::quick(&result, true);
    app.elapsed = Duration::from_millis(12);
    app
}
fn frame(
    ctx: &Context,
    app: &mut Assistant,
    w: u32,
    h: u32,
    events: Vec<egui::Event>,
) -> FullOutput {
    ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
            events,
            ..Default::default()
        },
        |ui| app.draw(ui),
    )
}
fn tap(ctx: &Context, app: &mut Assistant, pos: Pos2) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            1280,
            828,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        )
        .textures_delta
        .clear();
    }
}
#[test]
fn results_keep_identity_and_reject_late_replies() {
    let ctx = Context::default();
    let home = tempfile::tempdir().unwrap();
    let mut app = fixture(&ctx, home.path());
    frame(&ctx, &mut app, 1280, 828, vec![])
        .textures_delta
        .clear();
    tap(&ctx, &mut app, pos2(282., 422.));
    assert_eq!(app.selected(), [1]);
    app.selection.sort_by(2, true);
    tap(&ctx, &mut app, pos2(952., 314.));
    frame(
        &ctx,
        &mut app,
        1280,
        828,
        vec![egui::Event::Text("Sword".into())],
    )
    .textures_delta
    .clear();
    assert_eq!(app.selection.query, "Sword");
    assert_eq!(app.selection.order(&app.table).len(), 1);
    let focus = ctx.memory(|m| m.focused());
    assert!(focus.is_some());
    let epoch = app.epoch;
    app.invalidate();
    app.sender
        .send(ResponseMsg {
            epoch,
            result: Ok(Reply::Table(Table::default())),
            elapsed: Duration::ZERO,
        })
        .unwrap();
    app.pump(&ctx);
    assert_eq!(app.table.rows.len(), 7);
    assert_eq!(app.league, PRACTICE);
    assert_eq!(app.selected(), [1]);
    assert_eq!(focus, ctx.memory(|m| m.focused()));
}
#[test]
fn preview() {
    let Some(dir) = std::env::var_os("POB2_PREVIEW_DIR") else {
        return;
    };
    let root = PathBuf::from(dir);
    std::fs::create_dir_all(&root).unwrap();
    for (name, w, h) in [
        ("quick", 1280, 828),
        ("quick-small", 900, 660),
        ("history", 1280, 828),
        ("first", 1040, 740),
        ("asks", 1280, 828),
        ("upgrade", 1280, 828),
        ("upgrade-small", 900, 660),
        ("consent", 1100, 760),
        ("roster", 1100, 760),
        ("import", 1100, 760),
        ("account-error", 1100, 760),
        ("uniques", 1280, 828),
        ("uniques-small", 900, 660),
        ("bases", 1280, 828),
        ("bases-small", 900, 660),
        ("exchange", 1280, 828),
        ("exchange-small", 900, 660),
        ("quote", 1120, 760),
        ("cache", 1200, 780),
        ("cache-small", 900, 660),
        ("cache-error", 1100, 760),
    ] {
        let ctx = Context::default();
        let home = tempfile::tempdir().unwrap();
        let mut app = fixture(&ctx, home.path());
        match name {
            "upgrade" | "upgrade-small" | "consent" | "roster" | "import" | "account-error" => {
                app.page = Page::Upgrade;
                app.league = "Practice".into();
                app.leagues = vec![app.league.clone()];
                let xml = crate::engine::DEMO.replace("level=\"1\" main", "level=\"75\" main");
                let p = crate::snapshots::local("Practice", "Sample", None, &xml, None).unwrap();
                let mut summary = p.summary().unwrap();
                summary.synced = AT;
                summary.undo = true;
                app.upgrade_reply(
                    &ctx,
                    super::upgrade::Answer::Ready(
                        vec![summary],
                        Arc::new(crate::account::Account::local(home.path())),
                    ),
                );
                let data = root.join("upgrade-data.json");
                if data.exists() {
                    app.table = serde_json::from_slice(&std::fs::read(data).unwrap()).unwrap()
                }
                if !name.starts_with("upgrade") {
                    app.open_character();
                    if name == "roster" {
                        let raw: serde_json::Value =
                            serde_json::from_str(include_str!("../../fixtures/character.json"))
                                .unwrap();
                        let first =
                            crate::account::Member::parse(&crate::item::hash("fixture"), &raw)
                                .unwrap();
                        let second = crate::account::Member {
                            name: "ExampleTwo".into(),
                            level: 70,
                            league: "Permanent".into(),
                            ..first.clone()
                        };
                        app.upgrade.roster = Some(crate::account::Roster {
                            members: vec![first, second],
                            excluded: 0,
                        });
                    }
                    if name == "import" && root.join("import-data.json").exists() {
                        let mut p = p;
                        p.body = serde_json::from_slice(
                            &std::fs::read(root.join("import-data.json")).unwrap(),
                        )
                        .unwrap();
                        p.name = "Example".into();
                        app.upgrade.preview = Some(super::upgrade::Review::prepare(p).unwrap());
                    }
                    if name == "account-error" {
                        app.notice = Some(Err(crate::account::Failure::Denied.to_string()))
                    }
                }
            }
            "uniques" | "uniques-small" | "bases" | "bases-small" | "exchange"
            | "exchange-small" | "quote" | "cache" | "cache-small" | "cache-error" => {
                market_preview(&mut app, name);
            }
            "history" => {
                app.page = Page::History;
                let db = storage::open(home.path(), false).unwrap();
                app.table = Table::history(&history::list(&db, PRACTICE, "", "", 100).unwrap(), AT);
            }
            "first" => {
                app.league.clear();
                app.leagues.clear();
                app.table = Table::default();
            }
            "asks" => {
                app.row = Some(app.table.rows[3].clone());
                app.sample = Some(SampleForm::default());
            }
            _ => {}
        }
        let mut full = frame(&ctx, &mut app, w, h, vec![]);
        full.append(frame(&ctx, &mut app, w, h, vec![]));
        full.append(frame(&ctx, &mut app, w, h, vec![]));
        render::raster(&ctx, full, w, h)
            .save(root.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn changing_owner_clears_formatted_output_and_details() {
    let ctx = Context::default();
    let home = tempfile::tempdir().unwrap();
    let mut app = fixture(&ctx, home.path());
    app.page = Page::History;
    app.row = Some(app.table.rows[0].clone());
    app.set_format(Format::Json);
    assert!(app.rendered.contains("Ashen Mantle"));
    app.clear_results();
    assert!(
        app.table.rows.is_empty()
            && app.rendered.is_empty()
            && app.row.is_none()
            && app.order.is_none()
    );
}

fn market_preview(app: &mut Assistant, screen: &str) {
    use crate::{
        catalog,
        market::{
            browse, cache,
            exchange::{CHAOS, DIV, EX},
        },
    };
    use serde_json::json;
    let mut db = storage::open(&app.home, true).unwrap();
    let mut feeds = json!({});
    for (i, key) in [
        "UniqueWeapons",
        "UniqueArmours",
        "UniqueAccessories",
        "UniqueFlasks",
        "UniqueCharms",
        "UniqueJewels",
        "UniqueSanctumRelics",
        "UniqueTablets",
    ]
    .into_iter()
    .enumerate()
    {
        let mut lines = vec![];
        for j in 1..=12 {
            lines.push(json!({"name":format!("Practice {} {j}",&key[6..]),"baseType":"Practice base","primaryValue":(i+j)as f64*1.1,"listingCount":j*8}));
        }
        if i == 2 {
            lines.push(json!({"name":"Headhunter","baseType":"Heavy Belt","primaryValue":284,"listingCount":344}))
        }
        feeds[key] = json!({"core":{"primary":"divine","rates":{"exalted":300}},"lines":lines});
    }
    let hour = AT - AT % 3600;
    let records = json!({"league":PRACTICE,"observed_at":storage::timestamp(AT),"categories":feeds,"hour":{"next_change_id":hour,"markets":[
        {"league":PRACTICE,"market_pair":[EX,DIV],"volume_traded":{(EX):30000,(DIV):100},"lowest_ratio":{(EX):290,(DIV):1},"highest_ratio":{(DIV):1,(EX):330}},
        {"league":PRACTICE,"market_pair":[CHAOS,EX],"volume_traded":{(CHAOS):2000,(EX):5600}},
        {"league":PRACTICE,"market_pair":["Metadata/Items/Currency/CurrencyAddModToMagic",EX],"volume_traded":{"Metadata/Items/Currency/CurrencyAddModToMagic":911,(EX):112}}
    ]}});
    let cat = std::env::var_os("POB2_PREVIEW_CATALOG")
        .and_then(|path| catalog::open(Path::new(&path)).unwrap());
    cache::import(&mut db, cat.as_ref(), PRACTICE, &records, AT).unwrap();
    let base = filters::base(PRACTICE, "Greatsword", 73, 0, 0).unwrap();
    price::record(
        &db,
        &Observation {
            league: PRACTICE.into(),
            key: base.key,
            url: base.url,
            observed_at: storage::timestamp(AT - 120),
            broader: false,
            matches: Some(5),
            gold_fee: None,
            asks: vec!["ex=15".into(), "ex=17".into(), "ex=18".into()],
        },
        AT,
    )
    .unwrap();
    let stale = screen.starts_with("cache");
    let at = AT + if stale { 25 * 3600 } else { 240 };
    let mut status = cache::status(&db, PRACTICE, cat.as_ref(), at).unwrap();
    app.market.preview_at = Some(at);
    assert_eq!(status.stamp.observed, Some(AT));
    assert_eq!(
        status.stamp.refreshed_local.as_deref(),
        Some(cache::local_text(AT).as_str())
    );
    if screen == "cache-error" {
        let error = "HTTP 429. Retry in 60 seconds";
        status.stamp.last_error = Some(error.into());
        status.categories.get_mut("UniqueWeapons").unwrap().failure = Some(error.into());
        app.notice = Some(Err(
            "Some categories failed to refresh. Previous prices and timestamps are preserved."
                .into(),
        ));
    }
    app.market.stamp = status.stamp.clone();
    app.market.catalog_missing = cat.is_none();
    app.market.status = Some(status.clone());
    if screen.starts_with("uniques") {
        app.page = Page::Uniques;
        app.table = browse::uniques(&db, PRACTICE, cat.as_ref(), at).unwrap();
        app.selection.filter("Headhunter".into());
    } else if screen.starts_with("bases") {
        app.page = Page::Bases;
        app.market.filter.level = Some(73);
        app.table = browse::bases(&db, PRACTICE, cat.as_ref(), app.market.filter, at).unwrap();
        app.selection.filter("sword".into());
    } else if screen.starts_with("cache") {
        app.page = Page::Cache;
        app.table = browse::coverage(&status)
    } else {
        app.page = Page::Exchange;
        app.table = browse::currencies(&db, PRACTICE, cat.as_ref(), at).unwrap();
        app.selection.filter("Orb".into());
        if screen == "quote" {
            let row = app.table.rows.iter().find(|row| row.id == "div").unwrap();
            let mut form = market::Quote::from(row).unwrap();
            form.buy = "330".into();
            form.sell = "320".into();
            app.market.quote = Some(form)
        }
    }
}
#[test]
fn market_keyboard_filter_ignores_other_leagues_and_preserves_focus() {
    let ctx = Context::default();
    let home = tempfile::tempdir().unwrap();
    let mut app = fixture(&ctx, home.path());
    market_preview(&mut app, "uniques");
    app.selection.filter(String::new());
    frame(&ctx, &mut app, 1280, 828, vec![])
        .textures_delta
        .clear();
    tap(&ctx, &mut app, pos2(410., 232.));
    let focus = ctx.memory(|m| m.focused());
    assert!(focus.is_some());
    for (i, c) in "Headhunter".char_indices() {
        app.selection.page = 8;
        frame(&ctx, &mut app, 1280, 828, vec![Event::Text(c.to_string())])
            .textures_delta
            .clear();
        assert_eq!(app.selection.query, "Headhunter"[..=i]);
        assert_eq!(app.selection.page, 0);
    }
    assert_eq!(app.selection.order(&app.table).len(), 1);
    let stamp = app.market.stamp.observed;
    for league in ["Wrong", PRACTICE] {
        app.market.generation = 3;
        app.market.pending.insert(league.into(), 3);
        app.market_sender
            .send(market::Message {
                league: league.into(),
                generation: 3,
                refreshed: true,
                result: Ok(crate::market::cache::Stamp {
                    observed: Some(50),
                    ..Default::default()
                }),
            })
            .unwrap();
        frame(&ctx, &mut app, 1280, 828, vec![])
            .textures_delta
            .clear();
        assert_eq!(focus, ctx.memory(|m| m.focused()));
        assert_eq!(app.league, PRACTICE);
        assert_eq!(app.selection.query, "Headhunter");
        assert!(!app.market.busy(league));
        if league != PRACTICE {
            assert_eq!(app.market.stamp.observed, stamp);
        } else {
            let started = Instant::now();
            while app.busy && started.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(5));
                frame(&ctx, &mut app, 1280, 828, vec![])
                    .textures_delta
                    .clear();
            }
            assert!(!app.busy);
            assert_eq!(app.market.stamp.observed, Some(AT));
            assert_eq!(app.selection.query, "Headhunter");
            assert_eq!(focus, ctx.memory(|m| m.focused()));
        }
    }
}
