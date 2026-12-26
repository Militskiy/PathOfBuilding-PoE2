use super::*;
use crate::desktop::preview::{fixture, frame, keyboard, market_preview};
fn finish(ctx: &Context, app: &mut Assistant) {
    let before = Instant::now();
    while app.busy && before.elapsed().as_secs() < 10 {
        std::thread::sleep(Duration::from_millis(4));
        app.pump(ctx);
    }
    assert!(!app.busy, "planner did not finish");
    assert!(app.craft.problem.is_none(), "{:?}", app.craft.problem);
}

#[test]
fn copied_items_bare_bases_and_late_replies() -> Result<()> {
    let ctx = Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = fixture(&ctx, dir.path());
    let row = app
        .table
        .rows
        .iter()
        .find(|r| r.extra_filter.starts_with("Greatsword "))
        .unwrap()
        .clone();
    let original = history::get(
        &storage::open(dir.path(), false)?,
        &app.league,
        "",
        row.loot_id.unwrap(),
        true,
    )?
    .item
    .unwrap()
    .raw;
    for page in [Page::Quick, Page::History, Page::Upgrade] {
        app.page = page;
        app.plan_row(&ctx, &row);
        finish(&ctx, &mut app);
        let item = app.craft.item.as_ref().unwrap();
        assert_eq!(item.base, "Greatsword");
        assert_eq!(item.item_level, 73);
        assert!(
            app.craft
                .report
                .as_ref()
                .is_some_and(|r| r.warnings.is_empty())
        );
    }
    assert_eq!(
        original,
        history::get(
            &storage::open(dir.path(), false)?,
            &app.league,
            "",
            row.loot_id.unwrap(),
            true
        )?
        .item
        .unwrap()
        .raw
    );
    market_preview(&mut app, "bases");
    let bare = if app.market.catalog_missing {
        // A price observation by itself cannot create a base row.
        assert!(app.table.rows.is_empty());
        let sword = &p::library().bases["Greatsword"];
        Row {
            market: Some(Box::new(Record::Base {
                base: crate::catalog::Base {
                    name: "Greatsword".into(),
                    item_class: sword.class.clone(),
                    drop_level: sword.drop_level,
                },
                item_level: 73,
                quality: 0,
                sockets: 0,
                samples: vec![],
            })),
            ..Default::default()
        }
    } else {
        app.table.rows.iter().find(|r|matches!(r.market.as_deref(),Some(Record::Base{base,..}) if base.name=="Greatsword")).context("Greatsword missing from indexed bases")?.clone()
    };
    app.plan_row(&ctx, &bare);
    assert!(app.craft.item.is_none());
    assert_eq!(
        app.craft.assumption,
        Some(("Greatsword".to_string(), 73, false))
    );
    app.crafting_run(&ctx, Some(Start::Assumed("Greatsword".into(), 82)));
    let old = app.epoch;
    app.invalidate();
    assert!(app.craft.cancel.check().is_err() && app.epoch > old);
    app.crafting_run(
        &ctx,
        Some(Start::Json(p::example("boots").into(), p::Goals::boots(80))),
    );
    finish(&ctx, &mut app);
    assert_eq!(app.craft.item.as_ref().unwrap().base, "Rough Greaves");
    keyboard(&ctx, &mut app, Key::Num8, Modifiers::ALT);
    finish(&ctx, &mut app);
    assert_eq!(app.page, Page::Crafting);
    let mut out = frame(&ctx, &mut app, 724, 480, vec![]);
    assert!(out.platform_output.commands.is_empty());
    out.textures_delta.clear();
    Ok(())
}

#[test]
fn render_crafting() -> Result<()> {
    let Some(dir) = std::env::var_os("POB2_CRAFT_PREVIEW") else {
        return Ok(());
    };
    let root = PathBuf::from(dir);
    std::fs::create_dir_all(&root)?;
    for (name, which, w, h, dpi) in [
        ("import", "", 1280, 828, 1),
        ("sword", "sword73", 1280, 828, 1),
        ("boots", "boots", 1450, 900, 1),
        ("one", "one-exalt", 1250, 900, 1),
        ("guarantee", "boots", 1320, 900, 1),
        ("materials", "boots", 1280, 828, 1),
        ("no-proof", "sword82", 960, 675, 1),
        ("track", "sword82", 1380, 900, 1),
        ("rehearsal", "sword82", 1430, 1010, 1),
        ("report", "one-exalt", 1210, 820, 1),
        ("trial", "one-exalt", 790, 665, 1),
        ("replace", "", 1340, 1000, 1),
        ("ring", "", 1230, 964, 1),
        ("upgrade", "", 1360, 920, 1),
        ("compact", "boots", 724, 480, 1),
        ("dpi", "", 900, 660, 2),
    ] {
        let ctx = Context::default();
        let home = tempfile::tempdir()?;
        let mut app = fixture(&ctx, home.path());
        app.switch(&ctx, Page::Crafting);
        if !which.is_empty() {
            app.crafting_run(
                &ctx,
                Some(Start::Json(
                    p::example(which).into(),
                    p::Goals::for_example(which),
                )),
            );
            finish(&ctx, &mut app);
        }
        if matches!(name, "guarantee" | "materials" | "no-proof") {
            app.craft.tab = if name == "materials" {
                Tab::Supplies
            } else {
                Tab::Review
            };
            if which == "boots" {
                app.craft.request.resources = p::Resources::boots_example(&app.league);
                app.crafting_run(&ctx, None);
                finish(&ctx, &mut app);
            }
        }
        if name == "replace" {
            let mut item = p::read_item(p::example("one-exalt"))?;
            let old = p::library().tier("Greatsword", "speed", 2)?;
            item.insert(p::Line::new(old, Some(vec![23.]))?)?;
            let mut goals = p::Goals::sword();
            goals.changes.insert(old.id.clone(), p::Intent::Replace);
            app.crafting_run(&ctx, Some(Start::Json(item.as_json()?, goals)));
            finish(&ctx, &mut app);
            app.craft.tab = Tab::Track;
            app.craft.request.strategy.replace = Some(old.id.clone());
            app.craft.request.strategy.risk = true;
            app.crafting_run(&ctx, None);
            finish(&ctx, &mut app);
            assert!(
                app.craft
                    .report
                    .as_ref()
                    .unwrap()
                    .progress
                    .next
                    .as_ref()
                    .unwrap()
                    .confirmation
            );
        }
        if name == "ring" {
            let raw = r#"{"version":1,"base":"Dusk Ring","itemLevel":82,"rarity":"Rare","quality":0,"prefixes":{"mana":20},"suffixes":{"fire":20},"sockets":[]}"#;
            let goals = p::Goals {
                targets: vec![p::Goal::tier("life", 1)],
                ..Default::default()
            };
            app.crafting_run(&ctx, Some(Start::Json(raw.into(), goals)));
            finish(&ctx, &mut app);
            app.craft.tab = Tab::Exalt;
            assert!(
                app.craft
                    .report
                    .as_ref()
                    .unwrap()
                    .odds
                    .exalt
                    .as_ref()
                    .unwrap()
                    .evidence
                    .is_some()
            );
        }
        if name == "upgrade" {
            let goals = p::Goals {
                final_rarity: Some(p::Rarity::Magic),
                ..Default::default()
            };
            app.crafting_run(
                &ctx,
                Some(Start::Json(
                    p::normal("Rough Greaves", 82)?.as_json()?,
                    goals,
                )),
            );
            finish(&ctx, &mut app);
            app.craft.tab = Tab::Review;
            assert!(
                app.craft
                    .report
                    .as_ref()
                    .unwrap()
                    .proof
                    .selected
                    .as_ref()
                    .unwrap()
                    .paths
                    .len()
                    > 1
            );
        }
        if name == "track" {
            app.craft.tab = Tab::Track;
            app.craft.request.strategy.risk = true;
            app.crafting_run(&ctx, None);
            finish(&ctx, &mut app);
        }
        if matches!(name, "rehearsal" | "trial") {
            app.craft.tab = Tab::Rehearsal;
            app.craft.request.strategy.risk = true;
            app.craft.request.resources.archive = true;
            if name == "trial" {
                app.craft.simulation.limit = 1;
                app.craft.request.strategy.grade = p::Grade::Ordinary;
            }
            app.rehearse(&ctx);
            finish(&ctx, &mut app);
            assert!(app.craft.report.as_ref().unwrap().rehearsal.is_some());
            assert!(app.craft.request.rehearsal.is_none());
        }
        if name == "report" {
            app.craft.tab = Tab::Report;
            app.craft_export(&ctx, Format::Markdown);
            finish(&ctx, &mut app);
            assert!(app.craft.export.as_ref().unwrap().text.contains("0.168%"));
        }
        let mut paint = || {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi as f32);
            ctx.run_ui(input, |ui| app.draw(ui))
        };
        let mut all = paint();
        all.append(paint());
        all.append(paint());
        assert!(all.platform_output.commands.is_empty());
        render::raster(&ctx, all, w * dpi, h * dpi).save(root.join(format!("{name}.png")))?;
    }
    Ok(())
}

#[test]
fn observed_result_and_undo_cross_the_worker_boundary() -> Result<()> {
    let ctx = Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = fixture(&ctx, dir.path());
    app.switch(&ctx, Page::Crafting);
    app.crafting_run(
        &ctx,
        Some(Start::Json(p::example("sword82").into(), p::Goals::sword())),
    );
    finish(&ctx, &mut app);
    assert!(app.craft.report.as_ref().unwrap().progress.next.is_none());
    app.craft.request.strategy.risk = true;
    app.crafting_run(&ctx, None);
    finish(&ctx, &mut app);
    app.rehearse(&ctx);
    let cancel = app.craft.cancel.clone();
    app.invalidate();
    assert!(cancel.check().is_err());
    app.craft.simulation.limit = 1;
    app.rehearse(&ctx);
    finish(&ctx, &mut app);
    assert!(app.craft.journal.is_empty());
    assert!(app.craft.report.as_ref().unwrap().rehearsal.is_some());
    app.craft_export(&ctx, Format::Json);
    finish(&ctx, &mut app);
    let doc: serde_json::Value = serde_json::from_str(&app.craft.export.as_ref().unwrap().text)?;
    assert_eq!(doc["rehearsal"]["primary"]["trials"], p::TRIALS);
    app.craft.simulation.seed += 1;
    app.craft.drop_obsolete_results();
    assert!(app.craft.export.is_none() && app.craft.report.as_ref().unwrap().rehearsal.is_none());
    let search = crate::trade::filters::base(
        &app.league,
        &app.craft.item.as_ref().unwrap().base,
        82,
        0,
        0,
    )?;
    let query = crate::trade::buyout(&search.url, &app.league)?;
    assert_eq!(
        query["filters"]["type_filters"]["filters"]["rarity"]["option"],
        "normal"
    );
    assert_eq!(
        query["filters"]["type_filters"]["filters"]["ilvl"]["min"],
        82
    );
    assert!(query["filters"]["trade_filters"]["filters"]["price"].is_null());
    let id = p::library().tier("Greatsword", "hybrid", 1)?.id.clone();
    app.crafting_task(
        &ctx,
        None,
        Some(Change::Record(Box::new(p::Observation {
            modifier: Some(id),
            rolls: Some(vec![75., 192.]),
            confirmed: true,
            acknowledge_cost: true,
            ..Default::default()
        }))),
    );
    finish(&ctx, &mut app);
    assert_eq!(app.craft.tab, Tab::Track);
    assert_eq!(app.craft.journal.len(), 1);
    assert!(app.craft.report.as_ref().unwrap().rehearsal.is_none());
    let current = app.craft.item.as_ref().unwrap();
    assert!(current.line("hybrid").is_some());
    assert_eq!(p::read_item(&app.craft.raw)?, *current);
    app.crafting_task(&ctx, None, Some(Change::Undo));
    finish(&ctx, &mut app);
    assert_eq!(app.craft.item.as_ref().unwrap().rarity, p::Rarity::Normal);
    assert!(app.craft.journal.is_empty());
    assert!(
        app.craft
            .report
            .as_ref()
            .unwrap()
            .progress
            .receipts
            .is_empty()
    );
    Ok(())
}
