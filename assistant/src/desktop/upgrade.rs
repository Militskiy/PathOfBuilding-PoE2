mod account_page;
mod launch;
use super::{
    panels::{choice, field, text_input},
    theme::*,
    *,
};
use crate::{
    account::{Account, Cancel, Member, Roster},
    engine::Runtime,
    gear,
    snapshots::{
        self, Preview, Summary,
        desktop::{Action, Preferences},
    },
};
use anyhow::ensure;

#[derive(Default)]
pub(super) struct Form {
    account: Option<Arc<Account>>,
    preferences: Preferences,
    launch: launch::State,
    pub(super) engine: Runtime,
    pub(super) summaries: Vec<Summary>,
    pub(super) name: String,
    pub(super) skill: String,
    pub(super) recent: String,
    selected: bool,
    pub(super) estimates: bool,
    pub(super) roster: Option<Roster>,
    pub(super) preview: Option<Arc<Review>>,
    read_only: Option<snapshots::TreeGap>,
    pub(super) details: bool,
    cancel: Cancel,
    selection: snapshots::Selection,
    compared: Vec<i64>,
}
impl Form {
    pub(super) fn cancel(&mut self) {
        self.cancel.cancel();
        self.cancel = Cancel::default();
        self.selection.change()
    }
    pub(super) fn reviewing(&self) -> bool {
        self.preview.is_some() || self.read_only.is_some()
    }
    pub(super) fn leave(&mut self, keep_comparison: bool) {
        self.cancel();
        self.details = false;
        self.preview = None;
        self.read_only = None;
        if !keep_comparison {
            self.compared.clear()
        }
    }
    pub(super) fn reset_league(&mut self) {
        self.leave(false);
        self.summaries.clear();
        self.name.clear();
        self.skill.clear();
        self.selected = false
    }
    pub(super) fn current(&self) -> Option<&Summary> {
        self.summaries.iter().find(|s| s.name == self.name)
    }
    pub(super) fn pick(&mut self) {
        self.skill = self
            .current()
            .and_then(|s| {
                s.skills
                    .iter()
                    .find(|v| Some(v.group) == s.preferred_group.or(s.main_group))
            })
            .map(|s| format!("#{}", s.group))
            .unwrap_or_default();
        self.compared.clear()
    }
}
pub(super) struct Review {
    proposal: Preview,
    summary: Summary,
    items: Vec<String>,
    totals: Option<String>,
    skills: Vec<String>,
}
impl Review {
    pub(super) fn prepare(p: Preview) -> Result<Arc<Self>> {
        let summary = p.summary()?;
        let layout = crate::build::Layout::from_xml(&p.body.xml)?;
        let items = layout
            .gear
            .iter()
            .chain(&layout.jewels)
            .map(|(slot, raw)| {
                let label = crate::item::Item::parse(raw)
                    .map(|i| i.name)
                    .unwrap_or_else(|_| "Special equipment".into());
                format!("{slot}  ·  {label}")
            })
            .collect();
        let skills = layout
            .skills
            .iter()
            .map(|skill| {
                format!(
                    "{} Lv {}  ·  Supports  {}",
                    skill.name,
                    skill.level,
                    skill.supports.len()
                )
            })
            .collect();
        let totals = p.body.totals.as_ref().map(gear::report::summary);
        Ok(Arc::new(Self {
            proposal: p,
            summary,
            items,
            totals,
            skills,
        }))
    }
}
pub(super) enum Answer {
    Ready(Vec<Summary>, Option<Arc<Account>>, Preferences),
    Preferences(Preferences),
    Roster(Roster),
    Imported(Arc<Review>),
    TreeGap(snapshots::TreeGap),
    Updated(Summary, String, Vec<Summary>),
    Results(Table, Vec<i64>),
}
fn reply(a: Answer) -> Result<Reply> {
    Ok(Reply::Upgrade(Box::new(a)))
}
impl Assistant {
    pub(super) fn load_characters(&mut self, ctx: &Context) {
        if self.upgrade.launch_pending() {
            return;
        }
        let account = self.upgrade.account.clone();
        let show_account = self.page == Page::Account;
        let league = self.league.clone();
        self.job(ctx, move |home| {
            let account =
                account.or_else(|| show_account.then(|| Arc::new(Account::desktop(&home))));
            let db = storage::open(&home, false)?;
            let preferences = Preferences::load(&db)?;
            let summaries = if league.is_empty() {
                vec![]
            } else {
                snapshots::list(&db, &league)?
            };
            reply(Answer::Ready(summaries, account, preferences))
        })
    }
    pub(super) fn upgrade_reply(&mut self, ctx: &Context, message: Answer) {
        match message {
            Answer::Ready(summaries, account, preferences) => {
                let u = &mut self.upgrade;
                u.account = account;
                u.preferences = preferences;
                let previous = u.current().map(|s| s.revision);
                u.summaries = summaries;
                if u.recent.is_empty() {
                    u.recent = "12".into()
                }
                u.selected = !self.upgrade_ids.is_empty();
                if u.current().is_none() {
                    u.name = u
                        .summaries
                        .iter()
                        .find(|s| u.preferences.matches(&s.league, &s.name))
                        .or_else(|| u.summaries.first())
                        .map(|s| s.name.clone())
                        .unwrap_or_default();
                    u.pick();
                } else if u.current().map(|s| s.revision) != previous {
                    u.pick();
                }
                if self.page == Page::Account {
                    return;
                }
                self.table.title = "Slot comparisons".into();
                self.table.summary = if u.name.is_empty() {
                    "Choose a saved character in Account to compare gear.".into()
                } else {
                    "Choose saved drops and compare both legal ring positions.".into()
                };
                if !u.compared.is_empty() {
                    // A trip to Account must not substitute newer drops for the ones on screen.
                    self.upgrade_ids = std::mem::take(&mut u.compared);
                    u.selected = true;
                    self.compare_gear(ctx);
                }
            }
            Answer::Preferences(preferences) => {
                self.upgrade.preferences = preferences;
                self.upgrade.launch.status = None;
            }
            Answer::Roster(roster) => {
                self.upgrade.roster = Some(roster);
                self.upgrade.read_only = None;
                self.upgrade.preview = None;
            }
            Answer::TreeGap(gap) => {
                self.upgrade.preview = None;
                self.upgrade.read_only = Some(gap);
            }
            Answer::Imported(p) => {
                self.upgrade.read_only = None;
                self.upgrade.preview = Some(p);
            }
            Answer::Updated(s, message, summaries) => {
                let same = self.upgrade.name == s.name && self.league == s.league;
                let ids = if same {
                    self.upgrade.compared.clone()
                } else {
                    vec![]
                };
                let old_skill = self
                    .upgrade
                    .current()
                    .and_then(|v| {
                        v.skills
                            .iter()
                            .find(|k| format!("#{}", k.group) == self.upgrade.skill)
                    })
                    .cloned();
                self.upgrade.preview = None;
                self.clear_results();
                if self.league != s.league {
                    self.change_market(ctx, s.league.clone());
                    self.upgrade.selected = false;
                }
                let s = summaries
                    .iter()
                    .find(|saved| saved.name == s.name && saved.revision == s.revision)
                    .cloned()
                    .unwrap_or(s);
                self.upgrade.summaries = summaries;
                self.upgrade.summaries.retain(|v| v.name != s.name);
                self.upgrade.name = s.name.clone();
                self.upgrade.preferences.select(&s.league, &s.name);
                self.upgrade.launch.status = None;
                self.upgrade.summaries.insert(0, s);
                self.upgrade.pick();
                if !ids.is_empty() {
                    self.upgrade.skill = old_skill
                        .as_ref()
                        .and_then(|previous| previous.resolve(&self.upgrade.current()?.skills))
                        .map(crate::build::Skill::key)
                        .unwrap_or_else(|| "#0".into());
                    self.upgrade.compared = ids;
                }
                self.notice = Some(Ok(message))
            }
            Answer::Results(table, ids) => {
                self.upgrade.compared = ids;
                self.order = None;
                self.selection.retain(&table);
                self.table = table;
                self.set_format(self.format)
            }
        }
    }
    fn compare_gear(&mut self, ctx: &Context) {
        let Some(s) = self.upgrade.current().cloned() else {
            return;
        };
        let source = if self.upgrade.selected && !self.upgrade_ids.is_empty() {
            Source::Ids(self.upgrade_ids.clone())
        } else {
            let Ok(n) = self.upgrade.recent.trim().parse::<u32>() else {
                self.notice = Some(Err("Enter a recent drop count.".into()));
                return;
            };
            Source::Recent(n)
        };
        let estimates = self.upgrade.estimates;
        let runtime = self.upgrade.engine.clone();
        let skill = (!self.upgrade.skill.is_empty()).then(|| self.upgrade.skill.clone());
        self.job(ctx, move |home| {
            let at = storage::now();
            let saved = snapshots::require(&storage::open(&home, false)?, &s.league, &s.name)?;
            ensure!(
                saved.revision == s.revision,
                "This character changed. Reopen Upgrade Check to load the latest version."
            );
            let mut comparison = gear::Check {
                source,
                last: None,
                skill,
                estimates,
            }
            .run(&home, &saved, &runtime, at)?;
            reply(Answer::Results(
                comparison.table(at),
                std::mem::take(&mut comparison.ids),
            ))
        })
    }
    fn link_or_refresh(&mut self, ctx: &Context, link: bool) {
        let Some(account) = self.upgrade.account.clone() else {
            return;
        };
        self.upgrade.cancel();
        let cancel = self.upgrade.cancel.clone();
        self.job(ctx, move |_| {
            let roster = if link {
                account.link(&cancel)?
            } else {
                account.roster()?
            };
            reply(Answer::Roster(roster))
        })
    }
    fn import_member(&mut self, ctx: &Context, member: Member) {
        let Some(account) = self.upgrade.account.clone() else {
            return;
        };
        let runtime = self.upgrade.engine.clone();
        self.job(ctx, move |home| {
            let old = snapshots::get(&storage::open(&home, false)?, &member.league, &member.name)?;
            match runtime.run(&home, |worker| {
                snapshots::download(&account, &member, old.as_ref(), worker)
            }) {
                Ok(proposal) => reply(Answer::Imported(Review::prepare(proposal)?)),
                Err(error) => match error.downcast::<snapshots::TreeGap>() {
                    Ok(gap) => reply(Answer::TreeGap(gap)),
                    Err(error) => Err(error),
                },
            }
        })
    }
    fn save_preview(&mut self, ctx: &Context) {
        let Some(preview) = self.upgrade.preview.clone() else {
            return;
        };
        let account = self.upgrade.account.clone();
        let ticket = self.upgrade.selection.ticket().desktop(Action::Select);
        self.job(ctx, move |home| {
            let result = snapshots::save_current(
                &home,
                &preview.proposal,
                account.as_deref(),
                &ticket,
                storage::now(),
            )?;
            reply(Answer::Updated(
                result.snapshot.summary()?,
                "Snapshot saved. Your build is available offline.".into(),
                snapshots::list(&storage::open(&home, false)?, &result.snapshot.league)?,
            ))
        })
    }
    fn update_selected(&mut self, ctx: &Context, undo: bool) {
        let Some(s) = self.upgrade.current().cloned() else {
            return;
        };
        let ticket = self.upgrade.selection.ticket().desktop(Action::Select);
        if undo {
            self.job(ctx, move |home| {
                let restored = snapshots::undo(
                    &mut storage::open(&home, true)?,
                    &s.league,
                    &s.name,
                    s.revision,
                    &ticket,
                )?;
                reply(Answer::Updated(
                    restored.summary()?,
                    "Restored the previous snapshot.".into(),
                    snapshots::list(&storage::open(&home, false)?, &restored.league)?,
                ))
            });
            return;
        }
        let Some(account) = self
            .upgrade
            .account
            .clone()
            .filter(|a| a.linked() && s.linked)
        else {
            self.notice = Some(Err("Sign in and select a linked character to sync.".into()));
            return;
        };
        let runtime = self.upgrade.engine.clone();
        self.job(ctx, move |home| {
            let old = snapshots::require(&storage::open(&home, false)?, &s.league, &s.name)?;
            ensure!(
                old.revision == s.revision,
                "The selected character changed. Reopen Account."
            );
            let saved = launch::sync(&home, &account, &runtime, &old, &ticket)?;
            let message = if saved.duplicate {
                "Already current. Previous undo point kept."
            } else {
                "Character synced. Undo is available."
            };
            reply(Answer::Updated(
                saved.snapshot.summary()?,
                message.into(),
                snapshots::list(&storage::open(&home, false)?, &saved.snapshot.league)?,
            ))
        })
    }
    pub(super) fn upgrade_controls(&mut self, ui: &mut Ui, r: Rect) {
        if self.upgrade.launch_pending() {
            ui.put(
                r.shrink(16.),
                Label::new("Checking the last character for launch sync…"),
            );
            return;
        }
        let x = r.left() + 16.;
        let edge = r.right() - 16.;
        let y = r.top() + 37.;
        let small = r.width() < 755.;
        let action = rect(
            edge - if small { 125. } else { 151. },
            y - 1.,
            if small { 125. } else { 151. },
            36.,
        );
        let width = (action.left() - x - 26.) / 3.;
        let a = rect(x, y, width, 34.);
        let b = a.translate(vec2(width + 8., 0.));
        let c = b.translate(vec2(width + 8., 0.));
        field(ui, a, "CHARACTER");
        field(ui, b, "POB2 SKILL");
        field(ui, c, "SAVED ITEMS");
        let selected = self.upgrade.current().cloned();
        let name = selected.as_ref().map_or_else(
            || "No saved character".into(),
            |s| format!("{} · Lv {}", s.name, s.level),
        );
        ui.put(a, Label::new(RichText::new(&name).color(PAPER)).truncate())
            .on_hover_text(name);
        let mut changed = false;
        let skills: Vec<_> = selected
            .iter()
            .flat_map(|s| {
                s.skills.iter().map(|k| {
                    (
                        format!("#{}", k.group),
                        format!("{} · Lv {} · #{}", k.name, k.level, k.group),
                    )
                })
            })
            .collect();
        changed |= choice(
            ui,
            b,
            "skill",
            &mut self.upgrade.skill,
            &skills,
            "Choose a skill",
        );
        let mut sources = vec![(false, "Recent".into())];
        if !self.upgrade_ids.is_empty() {
            sources.push((true, format!("Selected ({})", self.upgrade_ids.len())))
        }
        let input = if self.upgrade.selected {
            c
        } else {
            c.with_max_x(c.right() - 48.)
        };
        changed |= choice(
            ui,
            input,
            "compare-source",
            &mut self.upgrade.selected,
            &sources,
            "Recent",
        );
        if !self.upgrade.selected {
            changed |= text_input(
                ui,
                rect(c.right() - 42., y, 42., 34.),
                "last-gear",
                &mut self.upgrade.recent,
                "12",
            )
            .changed();
        }
        if button(
            ui,
            action,
            "gear-run",
            "Compare gear",
            true,
            !self.busy && selected.is_some(),
        ) {
            self.compare_gear(ui.ctx());
        }
        let sep = y + 43.;
        line(ui.painter(), pos2(x, sep), pos2(edge, sep), LINE);
        let y = sep + 7.;
        let account = rect(action.left(), y, action.width(), 33.);
        let stats = rect(account.left() - 112., y, 105., 33.);
        changed |= ui
            .put(
                stats,
                Checkbox::new(&mut self.upgrade.estimates, "Stats only"),
            )
            .changed();
        if changed {
            self.upgrade.leave(false);
            self.clear_results();
            self.table.title = "Slot comparisons".into()
        }
        if button(
            ui,
            account,
            "open-account",
            "Open Account",
            false,
            !self.busy,
        ) {
            self.switch(ui.ctx(), Page::Account);
            return;
        }
        let hint = self.upgrade.current().map_or_else(
            || "Choose a character in Account.".to_owned(),
            |s| {
                format!(
                    "{} · {} · Revision {}",
                    s.class,
                    s.origin.label(),
                    s.revision
                )
            },
        );
        ui.put(
            rect(x, y, stats.left() - x - 8., 33.),
            Label::new(RichText::new(&hint).color(MUTED)).truncate(),
        )
        .on_hover_text(hint);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updating_open_comparison_replays_original_ids_after_another_drop() -> Result<()> {
        let ctx = Context::default();
        let home = tempfile::tempdir()?;
        let mut app = Assistant::empty(&ctx, home.path().into());
        app.page = Page::Upgrade;
        app.league = "Practice".into();
        let mut db = storage::open(home.path(), true)?;
        let p = snapshots::local("Practice", "Offline", None, crate::engine::DEMO, None)?;
        let ticket = snapshots::Selection::default().ticket();
        let initial = snapshots::commit(&mut db, &p, None, &ticket, 1)?.snapshot;
        app.upgrade_reply(
            &ctx,
            Answer::Ready(
                vec![initial.summary()?],
                Some(Arc::new(Account::local(home.path()))),
                Preferences::default(),
            ),
        );
        app.upgrade.estimates = true;
        let item = include_str!("../../fixtures/ring.txt");
        for (i, text) in [item.to_owned(), item.replace("Trial Band", "Another Band")]
            .into_iter()
            .enumerate()
        {
            let run = loot::run(
                home.path(),
                &Options {
                    league: Some("Practice".into()),
                    offline: true,
                    record: true,
                    ..Default::default()
                },
                Source::Supplied(text),
                &mut WindowsHistory,
                2 + i as i64,
            )?;
            assert_eq!(run.table[0].loot_id, Some(i as i64 + 1));
        }
        let p = snapshots::local(
            "Practice",
            "Offline",
            Some(&initial),
            &crate::engine::DEMO.replace("+14", "+35"),
            None,
        )?;
        let updated = snapshots::commit(&mut db, &p, None, &ticket, 4)?.snapshot;
        app.upgrade.compared = vec![1];
        app.switch(&ctx, Page::Account);
        app.upgrade_reply(
            &ctx,
            Answer::Updated(updated.summary()?, "synced".into(), vec![]),
        );
        app.switch(&ctx, Page::Upgrade);
        let start = Instant::now();
        while app.busy && start.elapsed() < Duration::from_secs(8) {
            app.pump(&ctx);
            std::thread::sleep(Duration::from_millis(5))
        }
        assert!(!app.busy);
        assert!(app.table.summary.contains("revision 2"), "{:?}", app.notice);
        assert_eq!(app.table.rows.len(), 2);
        assert!(app.table.rows.iter().all(|row| row.loot_id == Some(1)));
        assert_eq!(app.upgrade.compared, vec![1]);
        let opt = Options {
            league: Some("Practice".into()),
            record: true,
            offline: true,
            ..Default::default()
        };
        let raw=serde_json::json!([item,"Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 4/10"]).to_string();
        let mixed = loot::run(
            home.path(),
            &opt,
            Source::Supplied(raw),
            &mut WindowsHistory,
            10,
        )?;
        app.sender
            .send(ResponseMsg {
                epoch: app.epoch,
                result: Ok(Assistant::quick_reply(mixed, opt, false)),
                elapsed: Duration::ZERO,
            })
            .unwrap();
        app.pump(&ctx);
        assert!(app.market.saved.is_some() && !app.market.repriceable());
        app.switch(&ctx, Page::Quick);
        assert_eq!(app.table.rows.len(), 2);
        assert_eq!(app.batch.as_ref().unwrap().0.at, 10);
        app.market.stamp.observed = Some(5);
        let mut summary = updated.summary()?;
        summary.league = "Other".into();
        app.page = Page::Upgrade;
        app.upgrade_reply(&ctx, Answer::Updated(summary, "synced".into(), vec![]));
        assert_eq!(app.league, "Other");
        assert!(app.market.stamp.observed.is_none() && app.market.saved.is_none());
        assert!(app.batch.is_none() && app.upgrade_ids.is_empty());
        Ok(())
    }
}

#[cfg(test)]
mod packaged {
    use super::*;
    use crate::desktop::preview::{frame, keyboard, tab_to};
    use crate::release::manifest::BASELINE;
    use std::{fs, path::Path};

    fn activate(ctx: &Context, app: &mut Assistant, name: &str) -> Result<()> {
        tab_to(ctx, app, name);
        let output = keyboard(ctx, app, Key::Enter, Modifiers::NONE);
        ensure!(
            output.platform_output.commands.is_empty(),
            "Unexpected system action"
        );
        finish(ctx, app, name)
    }

    fn finish(ctx: &Context, app: &mut Assistant, name: &str) -> Result<()> {
        let start = Instant::now();
        while app.busy || app.upgrade.launch_pending() {
            ensure!(
                start.elapsed() < Duration::from_secs(90),
                "Desktop timed out on {name}"
            );
            app.pump(ctx);
            std::thread::sleep(Duration::from_millis(6));
        }
        // Give the modal layer and the focus restoration pass time to settle.
        for _ in 0..3 {
            let mut frame = frame(ctx, app, 724, 480, vec![]);
            frame.textures_delta.clear();
            ensure!(
                frame.platform_output.commands.is_empty(),
                "Unexpected system action"
            );
        }
        println!(
            "Keyboard action {name} completed in {:.1} ms",
            crate::pack::millis(start)
        );
        Ok(())
    }

    fn restart(ctx: &Context, home: &Path, account: &Arc<Account>) -> Result<Assistant> {
        let mut app = Assistant::empty(ctx, home.into());
        app.upgrade.account = Some(account.clone());
        app.startup(ctx);
        finish(ctx, &mut app, "Launch")?;
        Ok(app)
    }

    fn current(home: &Path) -> Result<snapshots::Snapshot> {
        snapshots::require(&storage::open(home, false)?, "Practice", "Example")
    }

    fn save_local(home: &Path, league: &str, name: &str, at: i64) -> Result<()> {
        let preview = snapshots::local(league, name, None, crate::engine::DEMO, None)?;
        snapshots::commit(
            &mut storage::open(home, true)?,
            &preview,
            None,
            &snapshots::Selection::default().ticket(),
            at,
        )?;
        Ok(())
    }

    #[test]
    fn last_selection_survives_restart_and_local_characters_stay_offline() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        let (account, calls) = crate::account::tests::linked_run(home, false);
        let ctx = Context::default();
        ctx.enable_accesskit();
        let app = restart(&ctx, home, &account)?;
        assert!(!storage::database(home).exists());
        drop(app);
        save_local(home, "Practice", "Older", 10)?;
        save_local(home, "Practice", "Newer", 20)?;
        let mut app = restart(&ctx, home, &account)?;
        activate(&ctx, &mut app, "Account")?;
        assert_eq!(app.upgrade.name, "Newer");
        assert_eq!(app.upgrade.preferences, Preferences::default());
        activate(&ctx, &mut app, "Sync last character on launch")?;
        activate(&ctx, &mut app, "Saved character · Newer")?;
        activate(&ctx, &mut app, "Older ·")?;
        assert_eq!(app.upgrade.name, "Older");
        drop(app);
        let before = fs::read(storage::database(home))?;
        let mut app = restart(&ctx, home, &account)?;
        assert!(app.upgrade.launch.status.is_none());
        activate(&ctx, &mut app, "Upgrade Check")?;
        assert_eq!(app.upgrade.name, "Older");
        assert!(app.upgrade.preferences.sync_on_launch);
        assert!(app.upgrade.preferences.matches("Practice", "Older"));
        assert_eq!(calls(), ["grant"]);
        assert_eq!(fs::read(storage::database(home))?, before);
        activate(&ctx, &mut app, "Open Account")?;
        activate(&ctx, &mut app, "Sync last character on launch")?;
        let prefs = Preferences::load(&storage::open(home, false)?)?;
        assert!(!prefs.sync_on_launch && prefs.matches("Practice", "Older"));
        Ok(())
    }

    #[test]
    #[ignore = "requires an authenticated local Windows release"]
    fn roster_to_saved_build_to_one_action_sync() -> Result<()> {
        let home = tempfile::tempdir()?;
        let home = home.path();
        let (_pin, manifest, exe) = crate::release::verified_test_host()?;
        let id = &manifest.files[0].sha256;
        let dir = home.join("engines");
        fs::create_dir(&dir)?;
        fs::copy(exe.with_file_name(BASELINE), dir.join(format!("{id}.pack")))?;
        fs::write(
            dir.join("selection.json"),
            serde_json::to_vec(&serde_json::json!({"active":id,"previous":null}))?,
        )?;
        let (account, trace) = crate::account::tests::linked_run(home, true);
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut app = Assistant::empty(&ctx, home.into());
        app.page = Page::Account;
        app.upgrade_reply(
            &ctx,
            Answer::Ready(vec![], Some(account.clone()), Preferences::default()),
        );
        frame(&ctx, &mut app, 724, 480, vec![])
            .textures_delta
            .clear();
        // A restored login fetches the first roster on the player's action.
        assert_eq!(trace().len(), 1);
        activate(&ctx, &mut app, "Load characters")?;
        assert_eq!(trace().len(), 3);
        assert!(app.upgrade.roster.is_some(), "{:?}", app.notice);
        activate(&ctx, &mut app, "Example · Practice")?;
        assert!(app.upgrade.preview.is_some(), "{:?}", app.notice);
        assert!(
            !storage::database(home).exists(),
            "Preview wrote a database"
        );
        activate(&ctx, &mut app, "Save snapshot")?;
        let initial = current(home)?;
        assert_eq!(initial.body.origin, snapshots::Origin::Official);
        assert_eq!(initial.revision, 1);
        assert_eq!(initial.body.totals.as_ref().unwrap().skill, "Spark");
        assert_eq!(initial.body.link.as_ref().unwrap().class, "Ranger1");
        assert_eq!(
            crate::build::Layout::from_xml(&initial.body.xml)?.ascendancy,
            "Deadeye"
        );
        assert!(initial.body.warnings.iter().any(|w| w.contains("quest")));

        let drops = |text| {
            loot::run(
                home,
                &Options {
                    league: Some("Practice".into()),
                    offline: true,
                    record: true,
                    ..Default::default()
                },
                Source::Supplied(text),
                &mut WindowsHistory,
                storage::now(),
            )
        };
        let ring = include_str!("../../fixtures/ring.txt");
        drops(ring.to_owned())?;
        activate(&ctx, &mut app, "Upgrade Check")?;
        activate(&ctx, &mut app, "Compare gear")?;
        assert_eq!(app.upgrade.compared, [1], "{:?}", app.notice);
        drops(ring.replace("Trial Band", "Later Drop"))?;
        let count = trace().len();
        activate(&ctx, &mut app, "Open Account")?;
        activate(&ctx, &mut app, "Sync character")?;
        assert_eq!(trace().len(), count + 1);
        assert!(trace().last().unwrap().ends_with("/character/poe2/Example"));
        let synced = current(home)?;
        assert_eq!(synced.revision, 2, "{:?}", app.notice);
        let life = |s: &snapshots::Snapshot| s.body.totals.as_ref().unwrap().stat("life").unwrap();
        assert_eq!(life(&synced), life(&initial) + 30.);
        assert!(synced.undo);
        activate(&ctx, &mut app, "Upgrade Check")?;
        assert_eq!(app.upgrade.compared, [1]);
        assert_eq!(app.table.rows.len(), 2, "{:?}", app.notice);
        assert!(app.table.rows.iter().all(|r| r.loot_id == Some(1)));
        assert!(app.table.summary.contains("revision 2"));
        let before = fs::read(storage::database(home))?;
        activate(&ctx, &mut app, "Open Account")?;
        activate(&ctx, &mut app, "Sync character")?;
        assert!(matches!(&app.notice,Some(Err(e)) if e.contains("Squire")));
        assert_eq!(fs::read(storage::database(home))?, before);
        activate(&ctx, &mut app, "Undo")?;
        let reverted = current(home)?;
        assert_eq!(life(&reverted), life(&initial));
        assert_eq!(reverted.body.digest, initial.body.digest);
        assert!(!reverted.undo);
        activate(&ctx, &mut app, "Sign out")?;
        assert!(!account.linked());
        let saved = fs::read(storage::database(home))?;
        // Crafting uses the same offline build without loading another roster.
        activate(&ctx, &mut app, "Crafting")?;
        activate(&ctx, &mut app, "Magic Rough Greaves")?;
        activate(&ctx, &mut app, "Plan")?;
        activate(&ctx, &mut app, "Check character impact in PoB2")?;
        activate(&ctx, &mut app, "Compare on a copy")?;
        assert!(app.notice.is_none(), "{:?}", app.notice);
        assert_eq!(fs::read(storage::database(home))?, saved);
        assert_eq!(trace().len(), 6);
        drop(app);
        check_launch(home, life(&synced))?;
        println!(
            "Synthetic consent, renewal, roster, preview, save, manual and launch sync, both rings, rejection, Undo, cancellation, changed selection and sign-out passed"
        );
        Ok(())
    }

    fn check_launch(home: &Path, expected_life: f64) -> Result<()> {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let saved = fs::read(storage::database(home))?;
        let revision = current(home)?.revision;

        // A remembered login and an existing character do not opt a player in.
        let (restored, calls) = crate::account::tests::linked_run(home, false);
        let mut app = restart(&ctx, home, &restored)?;
        activate(&ctx, &mut app, "Account")?;
        assert!(!app.upgrade.preferences.sync_on_launch);
        assert!(app.upgrade.preferences.matches("Practice", "Example"));
        assert_eq!(fs::read(storage::database(home))?, saved);
        activate(&ctx, &mut app, "Sync last character on launch")?;
        assert!(app.upgrade.preferences.sync_on_launch);
        assert_eq!(calls(), ["grant"]);
        drop(app);

        // Neither another recent import nor a namesake in a different league
        // may divert the launch request. Quick Loot keeps its own last league.
        save_local(home, "Practice", "Newer", storage::now() + 1)?;
        save_local(home, "Other", "Example", storage::now() + 2)?;
        let (other, other_calls) =
            crate::account::tests::recorded_session(home, false, "different-subject");
        let app = restart(&ctx, home, &other)?;
        assert!(matches!(&app.upgrade.launch.status, Some(Err(e))
            if e.contains(&crate::account::Failure::Identity.to_string())));
        assert_eq!(other_calls(), ["grant"]);
        assert!(other.remembered());
        drop(app);
        let mut app = restart(&ctx, home, &restored)?;
        assert_eq!(app.page, Page::Quick);
        assert_eq!(app.league, "Other");
        assert!(
            matches!(app.upgrade.launch.status, Some(Ok(_))),
            "{:?}",
            app.upgrade.launch.status
        );
        assert_eq!(&calls()[..2], ["grant", "refresh"]);
        assert_eq!(calls().len(), 3);
        assert!(calls()[2].ends_with("/character/poe2/Example"));
        let automatic = current(home)?;
        assert_eq!(automatic.revision, revision + 1);
        assert_eq!(
            automatic.body.totals.as_ref().unwrap().stat("life"),
            Some(expected_life)
        );
        assert!(automatic.undo);
        let db = storage::open(home, false)?;
        assert_eq!(snapshots::require(&db, "Other", "Example")?.revision, 1);
        assert_eq!(snapshots::require(&db, "Practice", "Newer")?.revision, 1);
        drop(db);
        app.set_league(&ctx, "Practice".into());
        app.switch(&ctx, Page::Account);
        finish(&ctx, &mut app, "Return to Account")?;
        assert_eq!(app.upgrade.name, "Example");
        assert!(app.upgrade.roster.is_none());
        assert_eq!(calls().len(), 3);
        drop(app);

        // A rejected download must leave both the saved data and Undo intact.
        let saved = fs::read(storage::database(home))?;
        let app = restart(&ctx, home, &restored)?;
        assert!(matches!(&app.upgrade.launch.status, Some(Err(e)) if e.contains("Squire")));
        assert_eq!(fs::read(storage::database(home))?, saved);
        assert_eq!(calls().len(), 4);
        drop(app);

        // Hold the write slot until the request starts so both races are deterministic.
        let in_flight = || -> Result<Assistant> {
            let before = calls().len();
            let mut app = Assistant::empty(&ctx, home.into());
            app.upgrade.account = Some(restored.clone());
            app.startup(&ctx);
            let start = Instant::now();
            while calls().len() == before && app.upgrade.launch_pending() {
                ensure!(
                    start.elapsed() < Duration::from_secs(90),
                    "Sync did not start"
                );
                app.pump(&ctx);
                std::thread::sleep(Duration::from_millis(6));
            }
            assert_eq!(calls().len(), before + 1);
            Ok(app)
        };
        let mut db = storage::open(home, true)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut app = in_flight()?;
        app.switch(&ctx, Page::Account);
        tab_to(&ctx, &mut app, "Cancel");
        keyboard(&ctx, &mut app, Key::Enter, Modifiers::NONE);
        assert!(app.upgrade.launch.cancelling);
        tx.commit()?;
        finish(&ctx, &mut app, "Cancel launch sync")?;
        assert!(matches!(&app.upgrade.launch.status, Some(Err(e)) if e.contains("cancelled")));
        assert_eq!(fs::read(storage::database(home))?, saved);
        drop(app);

        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut app = in_flight()?;
        let mut prefs = Preferences::load(&tx)?;
        prefs.select("Other", "Example");
        prefs.save(&tx)?;
        tx.commit()?;
        finish(&ctx, &mut app, "Changed launch target")?;
        assert!(
            matches!(&app.upgrade.launch.status, Some(Err(e)) if e.contains("setting changed"))
        );
        assert_eq!(current(home)?.revision, automatic.revision);
        assert_eq!(Preferences::load(&db)?, prefs);
        drop(app);

        prefs.select("Practice", "Example");
        prefs.save(&db)?;
        restored.sign_out()?;
        let saved = fs::read(storage::database(home))?;
        let app = restart(&ctx, home, &restored)?;
        assert!(app.upgrade.launch.status.is_none());
        assert_eq!(calls().len(), 6);
        assert_eq!(fs::read(storage::database(home))?, saved);
        for token in [
            "synthetic-subject-17",
            "never-save",
            "fixture-code",
            "second-rotation",
            "access_token",
        ] {
            ensure!(
                !saved.windows(token.len()).any(|x| x == token.as_bytes()),
                "Credential marker persisted"
            );
        }
        Ok(())
    }
}
