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
