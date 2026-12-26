//! Synthetic egui rendering. No visible window, clipboard request or network.
use super::*;
use crate::{item::Item, price, trade::filters};
use std::path::Path;
const PRACTICE: &str = "Conquerors of Wraeclast";
const RING: &str = include_str!("../../fixtures/ring.txt");
const SWORD: &str = include_str!("../../fixtures/greatsword.txt");
const AT: i64 = 1_798_142_400;
pub(super) fn fixture(ctx: &Context, home: &Path) -> Assistant {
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
    app.batch = Some(Arc::new((result, Options::default())));
    app.elapsed = Duration::from_millis(12);
    app
}
pub(super) fn frame(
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
    let comparison: Table = serde_json::from_slice(
        &std::fs::read(root.join("upgrade-data.json"))
            .expect("Run the signed calculator test first to prepare upgrade-data.json"),
    )
    .unwrap();
    assert_eq!(comparison.title, "Slot comparisons");
    assert!(!comparison.rows.is_empty());
    let imported = std::fs::read(root.join("import-data.json"))
        .expect("Run the signed calculator test first to prepare import-data.json");
    for (name, w, h) in [
        ("quick", 1280, 828),
        ("quick-small", 900, 660),
        ("history", 1280, 828),
        ("first", 1040, 740),
        ("asks", 1280, 828),
        ("upgrade", 1280, 828),
        ("upgrade-small", 900, 660),
        ("account", 1280, 828),
        ("account-compact", 724, 480),
        ("account-dpi", 768, 540),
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
        ("updates", 1080, 760),
        ("recovery", 1000, 700),
        ("candidate", 1120, 760),
        ("empty", 1040, 740),
        ("long-name", 900, 660),
        ("syncing", 1100, 760),
        ("session-ended", 1080, 730),
        ("quick-compact", 724, 480),
        ("upgrade-compact", 724, 480),
        ("history-compact", 724, 480),
        ("bases-compact", 724, 480),
        ("uniques-compact", 724, 480),
        ("exchange-compact", 724, 480),
        ("cache-compact", 724, 480),
        ("failed-compact", 724, 480),
        ("asks-compact", 724, 480),
        ("quote-compact", 724, 480),
        ("candidate-compact", 724, 480),
        ("import-compact", 724, 480),
        ("conflicts-compact", 724, 480),
        ("conflicts", 1100, 760),
        ("quick-dpi", 900, 660),
        ("recovery-dpi", 768, 540),
        ("import-dpi", 768, 540),
        ("cache-dpi", 900, 660),
    ] {
        let ctx = Context::default();
        let home = tempfile::tempdir().unwrap();
        let mut app = fixture(&ctx, home.path());
        let filename = name;
        let dpi = if filename.ends_with("-dpi") { 2. } else { 1. };
        let name = filename
            .trim_end_matches("-compact")
            .trim_end_matches("-dpi");
        match name {
            "upgrade" | "upgrade-small" | "account" | "conflicts" | "consent" | "roster"
            | "import" | "account-error" | "syncing" | "long-name" | "session-ended" => {
                app.page = if name.starts_with("upgrade") {
                    Page::Upgrade
                } else {
                    Page::Account
                };
                app.league = "Practice".into();
                app.leagues = vec![app.league.clone()];
                let xml = crate::engine::DEMO.replace("level=\"1\" main", "level=\"75\" main");
                let p = crate::snapshots::local("Practice", "Sample", None, &xml, None).unwrap();
                let mut summary = p.summary().unwrap();
                summary.synced = AT;
                summary.undo = true;
                if name == "conflicts" {
                    with_conflict(&mut summary);
                    app.upgrade.details = true;
                }
                if name == "long-name" {
                    summary.name = "ExperimentingWithTheLongestCharacterName".into();
                    app.league = "A long private league name · 装備 Ω · Сезон".into();
                    summary.league.clone_from(&app.league);
                    app.leagues = vec![app.league.clone()];
                }
                let mut preferences = crate::snapshots::desktop::Preferences::default();
                let account = if matches!(name, "account" | "roster" | "syncing" | "long-name") {
                    summary.linked = true;
                    summary.origin = crate::snapshots::Origin::Official;
                    if matches!(name, "account" | "long-name") {
                        preferences.select(&app.league, &summary.name);
                        preferences.sync_on_launch = true;
                        crate::account::tests::linked_run(home.path(), false).0
                    } else {
                        crate::account::tests::desktop_fixture()
                    }
                } else {
                    Arc::new(crate::account::Account::local(home.path()))
                };
                let saved = if name == "consent" {
                    app.league.clear();
                    app.leagues.clear();
                    vec![]
                } else {
                    vec![summary]
                };
                app.upgrade_reply(
                    &ctx,
                    super::upgrade::Answer::Ready(saved, Some(account), preferences),
                );
                app.table = comparison.clone();
                if name == "syncing" {
                    app.busy = true;
                    app.notice = Some(Ok("Validating the complete character snapshot…".into()));
                }
                if !name.starts_with("upgrade")
                    && !matches!(name, "syncing" | "long-name" | "conflicts")
                {
                    if matches!(name, "roster" | "session-ended") {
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
                    if name == "import" {
                        let mut p = p;
                        p.body = serde_json::from_slice(&imported).unwrap();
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
            "updates" | "recovery" | "candidate" => update_preview(&mut app, name),
            "empty" => {
                app.table = Table::default();
            }
            "first" => {
                app.league.clear();
                app.leagues.clear();
                app.table = Table::default();
            }
            "failed" => {
                app.market.stamp.last_error = Some("HTTP 429. Retry in 60 seconds".into());
            }
            "asks" => {
                app.row = Some(app.table.rows[3].clone());
                app.sample = Some(SampleForm::default());
            }
            _ => {}
        }
        let mut render_frame = || {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            ctx.run_ui(input, |ui| app.draw(ui))
        };
        let mut full = render_frame();
        full.append(render_frame());
        full.append(render_frame());
        assert_eq!(full.pixels_per_point, dpi);
        render::raster(&ctx, full, w * dpi as u32, h * dpi as u32)
            .save(root.join(format!("{filename}.png")))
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

pub(super) fn market_preview(app: &mut Assistant, screen: &str) {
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
    ctx.enable_accesskit();
    for width in [724, 1280] {
        let t = crate::market::cache::local_text(AT);
        let height = if width == 724 { 480 } else { 828 };
        for observed in [None, Some(AT)] {
            app.market.stamp = crate::market::cache::Stamp {
                last_error: Some("Retry in 60 seconds".into()),
                observed,
                refreshed_local: observed.map(|_| t.clone()),
                ..Default::default()
            };
            app.market.preview_at = Some(AT + 25 * 3600);
            let mut output = frame(&ctx, &mut app, width, height, vec![]);
            output.textures_delta.clear();
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            let info = nodes
                .iter()
                .filter_map(|(_, n)| n.label().or(n.value()))
                .find(|label| label.starts_with("Market cache ·"))
                .expect("sidebar market label");
            assert!(info.contains("Retry in 60 seconds"));
            match observed {
                None => {
                    assert!(info.contains("Refresh failed") && info.contains("Never refreshed"))
                }
                Some(_) => assert!(info.contains("Stale · 25h") && info.contains(&t)),
            }
        }
    }
}

fn update_preview(app: &mut Assistant, screen: &str) {
    use crate::{pack, release::*};
    let current = Installed {
        hash: "a".repeat(64),
        revision: pack::Revision {
            source: "c14083d742bdd069946ae201381389bbcf9848dd".into(),
            version: "dev".into(),
            fork: "c14083d742bdd069946ae201381389bbcf9848dd".into(),
            tree: "1_0".into(),
            upstream: "cce19dded62c037ef570ebbcb7080dc18adb83cb".into(),
            bridge: 1,
            host_major: 0,
            runtime: pack::RUNTIME.into(),
            platform: pack::PLATFORM.into(),
            adapter: "b".repeat(64),
        },
    };
    let mut previous = current.clone();
    previous.revision.version = "0.28.0".into();
    previous.revision.source = "e149e23ace8f0af29a50b385d0703c28b3b74701".into();
    previous.hash = "c".repeat(64);
    let recovery = screen == "recovery";
    app.updates.status = Some(Status {
        application: HOST,
        active: (!recovery).then_some(current.clone()),
        previous: Some(previous.clone()),
        previous_application: Some(Restore {
            id: "original".into(),
            version: "0.0.9".into(),
        }),
        installed_application: None,
        can_recover_program: true,
        warnings: if recovery {
            vec![
                "The selected calculator failed verification. Quick Loot is still available."
                    .into(),
            ]
        } else {
            Vec::new()
        },
    });
    app.updates.open = true;
    app.updates.recovery = recovery;
    if screen == "candidate" {
        app.updates.proposal = Some(Proposal {
            kind: Kind::Engine,
            application: None,
            engine: previous.revision,
            bytes: 6931035,
            receipt: "b".repeat(64),
            checked_at: storage::now(),
        });
        app.updates.message = Some(Ok(
            "Signature checked. Review the proposed change before installing.".into(),
        ));
    } else if !recovery {
        app.updates.message=Some(Ok("Offline build. Choose a signed release folder or a .pack file to check a local update.".into()));
    }
}

pub(super) fn keyboard(
    ctx: &Context,
    app: &mut Assistant,
    key: Key,
    modifiers: Modifiers,
) -> FullOutput {
    let mut draw = |pressed: bool| {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(724., 480.))),
                events: vec![
                    Event::ModifiersChanged(modifiers),
                    Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed,
                        repeat: false,
                        modifiers,
                    },
                ],
                ..Default::default()
            },
            |ui| app.draw(ui),
        )
    };
    let mut result = draw(true);
    result.append(draw(false));
    result.textures_delta.clear();
    result
}
#[test]
fn keyboard_tabs_activate_and_restore_named_controls_at_minimum_size() {
    let ctx = Context::default();
    ctx.enable_accesskit();
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&ctx, dir.path());
    let mut first = frame(&ctx, &mut app, 724, 480, vec![]);
    first.textures_delta.clear();
    let update = first.platform_output.accesskit_update.unwrap();
    let names: Vec<_> = update
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label())
        .collect();
    for page in Page::ALL {
        assert!(
            names.contains(&page.title()),
            "missing {} in {:?}",
            page.title(),
            names
        );
    }
    for word in [
        "League ·",
        "Drop source ·",
        "Loot history ·",
        "Check for updates",
        "Refresh market",
        "Filter results",
        "Report details.",
        "Details for",
        "Select Ashen Mantle",
    ] {
        assert!(
            names.iter().any(|name| name.starts_with(word)),
            "missing {word} in {names:?}"
        );
    }
    keyboard(&ctx, &mut app, Key::PageDown, Modifiers::NONE);
    assert_eq!(app.selection.page, 1);
    keyboard(&ctx, &mut app, Key::PageUp, Modifiers::NONE);
    assert_eq!(app.selection.page, 0);
    keyboard(&ctx, &mut app, Key::F, Modifiers::COMMAND);
    let focus = ctx.memory(|m| m.focused()).expect("focus after Ctrl+F");
    frame(&ctx, &mut app, 724, 480, vec![Event::Text("Ashen".into())])
        .textures_delta
        .clear();
    assert_eq!(app.selection.query, "Ashen");
    assert_eq!(app.order.as_ref().unwrap().len(), 1);
    let result = keyboard(&ctx, &mut app, Key::Tab, Modifiers::NONE);
    assert_ne!(ctx.memory(|m| m.focused()), Some(focus));
    assert!(result.platform_output.commands.is_empty());
    // The final recovery action initially falls below the fold. Tab must
    // actually reveal it before activation, without touching an installation.
    update_preview(&mut app, "recovery");
    frame(&ctx, &mut app, 724, 480, vec![])
        .textures_delta
        .clear();
    tab_to(&ctx, &mut app, "Restore bundled calculator");
    for _ in 0..2 {
        frame(&ctx, &mut app, 724, 480, vec![])
            .textures_delta
            .clear();
    }
    let tree = frame(&ctx, &mut app, 724, 480, vec![])
        .platform_output
        .accesskit_update
        .unwrap();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    let rect = node.1.bounds().expect("restore action bounds");
    assert!(
        rect.y0 > 70. && rect.y1 < 480.,
        "recovery action is clipped {rect:?}"
    );
    keyboard(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.updates.open);
    // Never contact a configured release origin from an offscreen input test.
    app.updates.source = dir.path().to_string_lossy().to_string();
    keyboard(&ctx, &mut app, Key::U, Modifiers::ALT);
    assert!(app.updates.open);
    keyboard(&ctx, &mut app, Key::Num3, Modifiers::ALT);
    assert_eq!(app.page, Page::Quick);
    keyboard(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.updates.open);
    assert_eq!(app.selection.query, "Ashen");
    keyboard(&ctx, &mut app, Key::Num3, Modifiers::ALT);
    assert_eq!(app.page, Page::History);
    assert_eq!(app.league, PRACTICE);
    app.league.clear();
    app.upgrade_reply(
        &ctx,
        super::upgrade::Answer::Ready(
            vec![],
            Some(Arc::new(crate::account::Account::local(dir.path()))),
            Default::default(),
        ),
    );
    keyboard(&ctx, &mut app, Key::Num9, Modifiers::ALT);
    assert_eq!(app.page, Page::Account);
    assert!(app.league.is_empty());
}

fn with_conflict(summary: &mut crate::snapshots::Summary) {
    summary.conflicts = vec!["Ring 1".into(), "Boots".into()];
    summary.warnings = vec!["Reported level 77 conflicts with the latest import".into()];
    summary.level = 77;
    summary.synced = AT;
}

#[test]
fn scaled_desktops_can_reach_all_pages_and_selected_values_without_input_side_effects() {
    for page in Page::ALL {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let dir = tempfile::tempdir().unwrap();
        let mut app = fixture(&ctx, dir.path());
        app.page = page;
        let control = match page {
            Page::Quick => "Check drops",
            Page::Crafting => "Base item",
            Page::History => {
                let db = storage::open(dir.path(), false).unwrap();
                app.table = Table::history(&history::list(&db, PRACTICE, "", "", 100).unwrap(), AT);
                "History character"
            }
            Page::Upgrade => {
                app.table = Table::default();
                "Open Account"
            }
            Page::Account => {
                app.league.clear();
                app.upgrade_reply(
                    &ctx,
                    super::upgrade::Answer::Ready(
                        vec![],
                        Some(Arc::new(crate::account::Account::local(dir.path()))),
                        Default::default(),
                    ),
                );
                "Sign in with Path of Exile"
            }
            Page::Uniques | Page::Bases | Page::Exchange | Page::Cache => {
                let (screen, title, action) = match page {
                    Page::Uniques => ("uniques", "Unique index", "Search the index"),
                    Page::Bases => ("bases", "Crafting bases", "Item level"),
                    Page::Exchange => ("exchange", "Average prices", "Search the index"),
                    _ => ("cache", "Price coverage", "Import snapshot"),
                };
                market_preview(&mut app, screen);
                assert_eq!(app.table.title, title);
                action
            }
        };
        for (width, height, scale) in [
            (640., 380., 2.),
            (724., 480., 1.5),
            (860., 494., 1.75),
            (1120., 670., 1.25),
            (1520., 905., 1.),
        ] {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut response = ctx.run_ui(input, |ui| app.draw(ui));
            response.textures_delta.clear();
            assert_eq!(response.pixels_per_point, scale);
            assert!(response.platform_output.commands.is_empty());
            let update = response.platform_output.accesskit_update.unwrap();
            let labels: Vec<_> = update.nodes.iter().filter_map(|(_, n)| n.label()).collect();
            assert!(labels.contains(&page.title()));
            assert_eq!(
                labels.contains(&"Sync last character on launch"),
                page == Page::Account
            );
            if page == Page::Upgrade {
                for action in [
                    "Add character",
                    "Sync character",
                    "Sign in with Path of Exile",
                    "Undo",
                    "Saved character ·",
                ] {
                    assert!(!labels.iter().any(|label| label.starts_with(action)));
                }
            }
            assert!(
                labels.iter().any(|label| label.starts_with(control)),
                "{page:?} {width}x{height} is missing {control} in {labels:?}"
            );
            assert!(!response.shapes.is_empty());
        }
        assert_eq!(app.selected(), Vec::<i64>::new());
        if page == Page::Account {
            let item =
                crate::snapshots::local(PRACTICE, "Example", None, crate::engine::DEMO, None)
                    .unwrap();
            let mut s = item.summary().unwrap();
            with_conflict(&mut s);
            app.upgrade_reply(
                &ctx,
                super::upgrade::Answer::Ready(
                    vec![s],
                    Some(Arc::new(crate::account::Account::local(dir.path()))),
                    Default::default(),
                ),
            );
            tab_to(&ctx, &mut app, "Saved snapshot details");
            keyboard(&ctx, &mut app, Key::Enter, Modifiers::NONE);
            assert!(app.upgrade.details);
            let mut output = frame(&ctx, &mut app, 724, 480, vec![]);
            output.textures_delta.clear();
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            for expected in [
                "Ring 1",
                "Boots",
                "Reported level 77",
                &storage::timestamp(AT),
            ] {
                assert!(
                    nodes
                        .iter()
                        .filter_map(|(_, n)| n.label().or(n.value()))
                        .any(|label| label.contains(expected)),
                    "missing {expected}"
                );
            }
            keyboard(&ctx, &mut app, Key::Escape, Modifiers::NONE);
            assert!(!app.upgrade.details);
        }
    }
}

pub(super) fn tab_to(ctx: &Context, app: &mut Assistant, label: &str) -> Id {
    let mut visited = vec![];
    for _ in 0..52 {
        let response = keyboard(ctx, app, Key::Tab, Modifiers::NONE);
        assert!(response.platform_output.commands.is_empty());
        let next = response.platform_output.accesskit_update.unwrap();
        if let Some(text) = next
            .nodes
            .iter()
            .find(|(id, _)| *id == next.focus)
            .and_then(|(_, node)| node.label())
        {
            if text.starts_with(label) {
                return ctx.memory(|m| m.focused()).expect("keyboard focus");
            }
            visited.push(text.to_string());
        }
    }
    panic!("Could not reach {label} by Tab. Visited {visited:?}");
}
#[test]
fn keyboard_selects_opens_and_copies_one_row_to_an_offscreen_output() {
    // Capture egui's request without involving eframe or the system clipboard.
    let ctx = Context::default();
    ctx.enable_accesskit();
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&ctx, dir.path());
    frame(&ctx, &mut app, 724, 480, vec![])
        .textures_delta
        .clear();
    tab_to(&ctx, &mut app, "Select Ashen Mantle");
    keyboard(&ctx, &mut app, Key::Space, Modifiers::NONE);
    assert_eq!(app.selected(), [1]);
    let row = tab_to(&ctx, &mut app, "Details for Ashen Mantle");
    let opened = keyboard(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert!(opened.platform_output.commands.is_empty());
    assert_eq!(app.row.as_ref().and_then(|r| r.loot_id), Some(1));
    tab_to(&ctx, &mut app, "Copy row and details");
    let copied = keyboard(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert!(
        matches!(copied.platform_output.commands.as_slice(),[OutputCommand::CopyText(text)]
        if text.contains("Ashen Mantle") && text.contains("12 Div"))
    );
    keyboard(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    assert!(app.row.is_none());
    assert_eq!(ctx.memory(|m| m.focused()), Some(row));
    frame(&ctx, &mut app, 724, 480, vec![])
        .textures_delta
        .clear();
    assert_eq!(ctx.memory(|m| m.focused()), Some(row));
    assert_eq!(app.selected(), [1]);
}
