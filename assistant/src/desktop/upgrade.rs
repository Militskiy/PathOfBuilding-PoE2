use super::{
    panels::{choice, field, text_input},
    theme::*,
    *,
};
use crate::{
    account::{Account, Cancel, Member, Roster},
    engine::Runtime,
    gear,
    snapshots::{self, Preview, Summary},
};
use anyhow::ensure;

#[derive(Default)]
pub(super) struct Form {
    account: Option<Arc<Account>>,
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
    pub(super) dialog: bool,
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
    pub(super) fn leave(&mut self) {
        self.cancel();
        self.dialog = false;
        self.details = false;
        self.preview = None;
        self.read_only = None;
        self.compared.clear()
    }
    pub(super) fn reset_league(&mut self) {
        self.leave();
        self.summaries.clear();
        self.name.clear();
        self.skill.clear();
        self.selected = false
    }
    fn current(&self) -> Option<&Summary> {
        self.summaries.iter().find(|s| s.name == self.name)
    }
    fn pick(&mut self) {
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
    Ready(Vec<Summary>, Arc<Account>),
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
        let account = self.upgrade.account.clone();
        let league = self.league.clone();
        self.job(ctx, move |home| {
            let account = account.unwrap_or_else(|| Arc::new(Account::desktop(&home)));
            let summaries = if league.is_empty() {
                vec![]
            } else {
                snapshots::list(&storage::open(&home, false)?, &league)?
            };
            reply(Answer::Ready(summaries, account))
        })
    }
    pub(super) fn upgrade_reply(&mut self, ctx: &Context, message: Answer) {
        match message {
            Answer::Ready(summaries, account) => {
                let u = &mut self.upgrade;
                u.account = Some(account);
                u.summaries = summaries;
                if u.recent.is_empty() {
                    u.recent = "12".into()
                }
                u.selected = !self.upgrade_ids.is_empty();
                if let Some(owner) = u.summaries.iter().find(|s| s.name == self.form.owner) {
                    u.name = owner.name.clone()
                } else if u.current().is_none() {
                    u.name = u
                        .summaries
                        .first()
                        .map(|s| s.name.clone())
                        .unwrap_or_default()
                }
                u.pick();
                self.table.title = "Slot comparisons".into();
                self.table.summary = if u.name.is_empty() {
                    "Add a character to preview a complete build.".into()
                } else {
                    "Choose saved drops and compare both legal ring positions.".into()
                };
            }
            Answer::Roster(roster) => {
                self.upgrade.roster = Some(roster);
                self.upgrade.read_only = None;
                self.upgrade.preview = None;
                self.upgrade.dialog = true;
            }
            Answer::TreeGap(gap) => {
                self.upgrade.preview = None;
                self.upgrade.read_only = Some(gap);
                self.upgrade.dialog = true;
            }
            Answer::Imported(p) => {
                self.upgrade.read_only = None;
                self.upgrade.preview = Some(p);
                self.upgrade.dialog = true;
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
                self.upgrade.dialog = false;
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
                self.upgrade.summaries.insert(0, s);
                self.upgrade.pick();
                self.table.title = "Slot comparisons".into();
                self.table.summary = message.clone();
                if !ids.is_empty() {
                    self.upgrade.skill = old_skill
                        .as_ref()
                        .and_then(|previous| previous.resolve(&self.upgrade.current()?.skills))
                        .map(crate::build::Skill::key)
                        .unwrap_or_else(|| "#0".into());
                    self.upgrade_ids = ids;
                    self.upgrade.selected = true;
                    self.compare_gear(ctx);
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
        let ticket = self.upgrade.selection.ticket();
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
        let ticket = self.upgrade.selection.ticket();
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
            self.open_character(ctx);
            return;
        };
        let runtime = self.upgrade.engine.clone();
        self.job(ctx, move |home| {
            let old = snapshots::require(&storage::open(&home, false)?, &s.league, &s.name)?;
            ensure!(
                old.revision == s.revision,
                "The selected character changed. Reopen Upgrade Check."
            );
            let member = old.body.link.as_ref().context("Add this character first")?;
            let p = runtime.run(&home, |worker| {
                snapshots::download(&account, member, Some(&old), worker)
            })?;
            let saved =
                snapshots::save_current(&home, &p, Some(&account), &ticket, storage::now())?;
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
    pub(super) fn open_character(&mut self, ctx: &Context) {
        self.upgrade.dialog = true;
        self.upgrade.preview = None;
        self.notice = None;
        if self.upgrade.roster.is_none()
            && self
                .upgrade
                .account
                .as_ref()
                .is_some_and(|a| a.remembered())
        {
            self.link_or_refresh(ctx, false);
        }
    }
    pub(super) fn upgrade_controls(&mut self, ui: &mut Ui, r: Rect) {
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
        field(
            ui,
            a,
            &format!("CHARACTER · {}", self.upgrade.summaries.len()),
        );
        field(ui, b, "POB2 SKILL");
        field(ui, c, "SAVED ITEMS");
        let choices = self
            .upgrade
            .summaries
            .iter()
            .map(|s| (s.name.clone(), format!("{} · Lv {}", s.name, s.level)))
            .collect::<Vec<_>>();
        let mut changed = choice(
            ui,
            a,
            "character",
            &mut self.upgrade.name,
            &choices,
            "Add character",
        );
        if changed {
            self.upgrade.pick()
        }
        let selected = self.upgrade.current().cloned();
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
            if selected.is_none() {
                "Add character"
            } else {
                "Compare gear"
            },
            true,
            !self.busy,
        ) {
            if selected.is_none() {
                self.open_character(ui.ctx())
            } else {
                self.compare_gear(ui.ctx())
            }
        }
        let sep = y + 43.;
        line(ui.painter(), pos2(x, sep), pos2(edge, sep), LINE);
        let y = sep + 7.;
        let sync = rect(action.left(), y, action.width(), 33.);
        let undo = rect(sync.left() - 78., y, 70., 33.);
        let account = rect(undo.left() - 110., y, 102., 33.);
        let stats = rect(account.left() - 112., y, 105., 33.);
        changed |= ui
            .put(
                stats,
                Checkbox::new(&mut self.upgrade.estimates, "Stats only"),
            )
            .changed();
        if changed {
            self.upgrade.leave();
            self.clear_results();
            self.table.title = "Slot comparisons".into()
        }
        if button(ui, account, "characters", "Characters", false, !self.busy) {
            self.open_character(ui.ctx())
        }
        if button(
            ui,
            undo,
            "undo",
            "Undo",
            false,
            !self.busy && selected.as_ref().is_some_and(|s| s.undo),
        ) {
            self.update_selected(ui.ctx(), true)
        }
        if button(
            ui,
            sync,
            "sync",
            "Sync character",
            false,
            !self.busy && selected.is_some(),
        ) {
            self.update_selected(ui.ctx(), false)
        }
        let (status, color) = if self.busy {
            ("Working…".into(), MUTED)
        } else if let Some(s) = selected.as_ref() {
            let stamp = storage::timestamp(s.synced)
                .replace('T', " ")
                .replace('Z', " UTC");
            if !s.conflicts.is_empty() {
                (
                    format!("Review slots ({}) · {stamp}", s.conflicts.len()),
                    AMBER,
                )
            } else if !s.warnings.is_empty() {
                (
                    format!("Review notes ({}) · {stamp}", s.warnings.len()),
                    AMBER,
                )
            } else {
                (
                    format!("{} · {stamp}", s.origin.label()),
                    if s.linked { TEAL } else { MUTED },
                )
            }
        } else {
            ("No saved character".into(), MUTED)
        };
        let area = rect(x, y, (stats.left() - x - 6.).max(60.), 32.);
        if selected.is_some() && !self.busy {
            let response = click(ui, area, "saved-snapshot");
            response.widget_info(|| {
                WidgetInfo::labeled(
                    Role::Button,
                    true,
                    format!("Saved snapshot details · {status}"),
                )
            });
            if response.has_focus() || response.hovered() {
                stroke(ui.painter(), area, 4, TEAL);
            }
            super::grid::clipped(
                ui.painter(),
                area.shrink2(vec2(12., 0.)).translate(vec2(-8., 0.)),
                &status,
                body(13.),
                color,
            );
            right(
                ui.painter(),
                area.right_center() - vec2(5., 0.),
                "›",
                strong(18.),
                color,
            );
            if response
                .on_hover_text(format!("{status}\nOpen saved snapshot details"))
                .clicked()
            {
                self.upgrade.details = true;
            }
        } else {
            ui.put(
                area,
                Label::new(RichText::new(&status).color(color).size(13.)).truncate(),
            )
            .on_hover_text(status);
        }
    }
}

impl Assistant {
    pub(super) fn character_dialog(&mut self, ctx: &Context) {
        if self.upgrade.details {
            self.upgrade.details = self.upgrade.current().is_some_and(|s| {
                !modal(ctx, Id::unique("saved-snapshot"), "Saved snapshot", Some("Close"), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.label(RichText::new(format!("{} · {} · {}", s.name, s.league, s.class)).color(GOLD));
                    ui.label(format!("{} · Revision {} · {}", s.origin.label(), s.revision, storage::timestamp(s.synced)));
                    ui.label(format!("Imported level {} · Weapon set {} · {}", s.imported_level, s.weapon_set, if s.skill.is_empty() { "No main skill" } else { &s.skill }));
                    if !s.conflicts.is_empty() {
                        ui.separator();
                        ui.colored_label(AMBER, "Manual reports conflict with the saved build");
                        for slot in &s.conflicts {
                            ui.label(slot);
                        }
                        ui.label("The original reports are still saved. Review these slots before relying on a comparison.");
                    }
                    if !s.warnings.is_empty() {
                        ui.separator();
                        for warning in &s.warnings {
                            ui.colored_label(AMBER, warning);
                        }
                    }
                    if s.undo {
                        ui.separator();
                        ui.label("Undo is available on Upgrade Check.");
                    }
                })
            });
            return;
        }
        if !self.upgrade.dialog || self.page != Page::Upgrade {
            return;
        }
        let mut pick = None;
        let mut save = false;
        let mut sign_in = false;
        let mut demo = false;
        let mut refresh = false;
        let mut back = false;
        let mut sign_out = false;

        let linked = self.upgrade.account.as_ref().is_some_and(|a| a.linked());
        let available = self.upgrade.account.as_ref().is_some_and(|a| a.available());
        let problem = self
            .upgrade
            .account
            .as_ref()
            .and_then(|a| a.credential_problem());
        let title = if self.upgrade.read_only.is_some() {
            "Character details · Read only"
        } else if self.upgrade.preview.is_some() {
            "Review this snapshot"
        } else if linked || self.upgrade.roster.is_some() {
            "Choose a PoE2 character"
        } else {
            "Link Path of Exile"
        };
        let close = modal(
            ctx,
            Id::unique("native-consent"),
            title,
            Some(if self.busy { "Cancel" } else { "Close" }),
            |ui| {
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                if let Some(gap) = &self.upgrade.read_only {
                    ui.strong(format!("{} · Level {}", gap.class, gap.level));
                    ui.colored_label(AMBER, gap.to_string());
                    ui.label("The following details come from GGG. Saving and comparisons are disabled for this preview.");
                    ui.strong(format!("Equipment · {}", gap.items.len()));
                    ui.label(gap.items.join(" · "));
                    ui.strong(format!("Skills · {}", gap.skills.len()));
                    ui.label(gap.skills.join(" · "));
                    back = ui.button("Back").clicked();
                } else if let Some(review) = &self.upgrade.preview {
                    review.display(ui);
                    ui.horizontal(|ui| {
                        back = ui.add_enabled(!self.busy, Button::new("Back")).clicked();
                        save = ui
                            .add_enabled(!self.busy, primary("Save snapshot"))
                            .clicked()
                    });
                } else if linked || self.upgrade.roster.is_some() {
                    ui.label("Previewing a build does not change your saved characters.");
                    if linked && !self.busy {
                        if self
                            .upgrade
                            .account
                            .as_ref()
                            .is_some_and(|a| a.remembered())
                        {
                            ui.colored_label(TEAL, "Sign-in saved for this Windows user.");
                        } else {
                            ui.colored_label(
                                AMBER,
                                "This sign-in will end when you close the app.",
                            );
                        }
                    }
                    if let Some(roster) = &self.upgrade.roster {
                        pick = show_members(ui, roster, !self.busy && linked)
                    }
                    if !linked && !self.busy {
                        ui.colored_label(AMBER, "This session ended. Sign in again to sync.");
                        sign_in = ui.button("Sign in with Path of Exile").clicked();
                    }
                    ui.horizontal_wrapped(|ui| {
                        refresh = ui
                            .add_enabled(!self.busy && linked, Button::new("Refresh roster"))
                            .clicked();
                        sign_out = ui.button("Sign out").clicked();
                    });
                } else {
                    sign_in = show_consent(ui, available, self.busy);
                    if problem.is_some() && !self.busy {
                        sign_out = ui.button("Forget saved login").clicked();
                    }
                }
                if let Some(issue) = &problem {
                    ui.colored_label(AMBER, issue.to_string());
                }
                if self.upgrade.preview.is_none() && self.upgrade.read_only.is_none() && !linked {
                    ui.separator();
                    demo = ui
                        .add_enabled(!self.busy, Button::new("Preview offline sample"))
                        .on_hover_text("Synthetic Ranger · Practice league · no network access")
                        .clicked();
                }
                if let Some(Err(message)) = &self.notice {
                    ui.colored_label(BAD, message);
                }
                if self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Waiting for authorization or validating the build…");
                    });
                }
            },
        );
        if close || sign_out {
            let mut outcome = Ok(());
            if sign_out {
                if let Some(account) = &self.upgrade.account {
                    outcome = account.sign_out();
                }
                self.upgrade.roster = None
            }
            self.upgrade.cancel();
            self.upgrade.preview = None;
            self.upgrade.read_only = None;
            self.upgrade.dialog = false;
            self.invalidate();
            if sign_out {
                self.notice = Some(match outcome {
                    Ok(()) => Ok("Signed out. Saved builds are available offline.".into()),
                    Err(error) => Err(format!(
                        "Signed out of this window. Could not clear the saved login. {error}"
                    )),
                })
            }
        } else if back {
            self.upgrade.preview = None;
            self.upgrade.read_only = None;
            self.notice = None
        } else if demo {
            let engine = self.upgrade.engine.clone();
            self.job(ctx, move |home| {
                let raw: serde_json::Value =
                    serde_json::from_str(include_str!("../../fixtures/complete.json"))?;
                let member = Member::parse(&crate::item::hash("synthetic-offline-profile"), &raw)?;
                let saved =
                    snapshots::get(&storage::open(&home, false)?, &member.league, &member.name)?;
                let p = engine.run(&home, |worker| {
                    snapshots::synthetic(
                        &member,
                        serde_json::json!({"character":raw}),
                        saved.as_ref(),
                        worker,
                    )
                })?;
                reply(Answer::Imported(Review::prepare(p)?))
            })
        } else if save {
            self.save_preview(ctx)
        } else if let Some(member) = pick {
            self.import_member(ctx, member)
        } else if sign_in || refresh {
            self.upgrade.roster = None;
            self.link_or_refresh(ctx, sign_in)
        }
    }
}

impl Review {
    fn display(&self, ui: &mut Ui) {
        let summary = &self.summary;
        ui.label(RichText::new(summary.origin.label()).color(TEAL));
        ui.label(
            RichText::new(format!(
                "{} · {} · {} · Level {}",
                summary.name, summary.league, summary.class, summary.level
            ))
            .color(GOLD),
        );
        if let Some(totals) = &self.totals {
            ui.label(totals);
        }
        ui.label(format!(
            "{} equipped items · {} enabled skill groups · weapon set {}",
            self.items.len(),
            self.skills.len(),
            summary.weapon_set
        ));
        ui.separator();
        ScrollArea::vertical()
            .id_salt("review-gear")
            .max_height(174.)
            .show(ui, |ui| {
                for line in self.items.iter().chain(&self.skills) {
                    ui.label(line);
                }
            });
        for warning in &summary.warnings {
            ui.colored_label(AMBER, warning);
        }
        if self.proposal.previous > 0 {
            ui.label("The existing snapshot will be available through Undo. Manual reports are kept separately.");
        }
        ui.separator();
    }
}
fn show_members(ui: &mut Ui, roster: &Roster, enabled: bool) -> Option<Member> {
    if roster.members.is_empty() {
        ui.colored_label(AMBER, "No available PoE2 characters.");
    }
    let mut choice = None;
    ScrollArea::vertical()
        .id_salt("roster")
        .max_height(220.)
        .show(ui, |ui| {
            for member in &roster.members {
                let button =
                    Button::new(member.display()).min_size(vec2(ui.available_width(), 34.));
                if ui.add_enabled(enabled, button).clicked() {
                    choice = Some(member.clone())
                }
            }
            reveal_focus(ui);
        });
    if roster.excluded > 0 {
        ui.label(format!("{} unavailable or expired", roster.excluded));
    }
    choice
}
fn show_consent(ui: &mut Ui, enabled: bool, busy: bool) -> bool {
    ui.label("Read your PoE2 characters and import one complete build. You choose which snapshot to save.");
    ui.separator();
    ui.label("GGG opens in your system browser and may warn that it cannot verify this public Path of Building client. Check the address and the requested character permission before approving.");
    ui.colored_label(TEAL, "Character read access only · account:characters");
    ui.label(
        "Windows Credential Manager remembers this login on this PC. Sign out to remove it. Saved builds stay available offline.",
    );
    if !enabled && !busy {
        ui.colored_label(AMBER, crate::account::Failure::Registration.to_string());
    }
    ui.add_enabled(
        enabled && !busy,
        primary("Sign in with Path of Exile").min_size(vec2(238., 35.)),
    )
    .clicked()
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
                Arc::new(Account::local(home.path())),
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
        app.upgrade_reply(
            &ctx,
            Answer::Updated(updated.summary()?, "synced".into(), vec![]),
        );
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
        let start = Instant::now();
        while app.busy {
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

    fn current(home: &Path) -> Result<snapshots::Snapshot> {
        snapshots::require(&storage::open(home, false)?, "Practice", "Example")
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
        let (account, trace) = crate::account::tests::linked_run(home);
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut app = Assistant::empty(&ctx, home.into());
        app.page = Page::Upgrade;
        app.league = "Practice".into();
        app.leagues.push(app.league.clone());
        app.upgrade_reply(&ctx, Answer::Ready(vec![], account.clone()));
        frame(&ctx, &mut app, 724, 480, vec![])
            .textures_delta
            .clear();
        // A restored login fetches the first roster on the player's action.
        assert_eq!(trace().len(), 1);
        activate(&ctx, &mut app, "+ Add character")?;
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
        activate(&ctx, &mut app, "Compare gear")?;
        assert_eq!(app.upgrade.compared, [1], "{:?}", app.notice);
        drops(ring.replace("Trial Band", "Later Drop"))?;
        let count = trace().len();
        activate(&ctx, &mut app, "Sync character")?;
        assert_eq!(trace().len(), count + 1);
        assert!(trace().last().unwrap().ends_with("/character/poe2/Example"));
        let synced = current(home)?;
        assert_eq!(synced.revision, 2, "{:?}", app.notice);
        let life = |s: &snapshots::Snapshot| s.body.totals.as_ref().unwrap().stat("life").unwrap();
        assert_eq!(life(&synced), life(&initial) + 30.);
        assert!(synced.undo);
        assert_eq!(app.upgrade.compared, [1]);
        assert_eq!(app.table.rows.len(), 2, "{:?}", app.notice);
        assert!(app.table.rows.iter().all(|r| r.loot_id == Some(1)));
        assert!(app.table.summary.contains("revision 2"));
        let before = fs::read(storage::database(home))?;
        activate(&ctx, &mut app, "Sync character")?;
        assert!(matches!(&app.notice,Some(Err(e)) if e.contains("Squire")));
        assert_eq!(fs::read(storage::database(home))?, before);
        activate(&ctx, &mut app, "Undo")?;
        let reverted = current(home)?;
        assert_eq!(life(&reverted), life(&initial));
        assert_eq!(reverted.body.digest, initial.body.digest);
        assert!(!reverted.undo);
        activate(&ctx, &mut app, "Characters")?;
        activate(&ctx, &mut app, "Sign out")?;
        assert!(!account.linked());
        assert_eq!(trace().len(), 6);
        let saved = fs::read(storage::database(home))?;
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
        println!(
            "Synthetic consent, restart, renewal, roster, preview, save, one-request sync, both rings, rejection, Undo and sign-out passed"
        );
        Ok(())
    }
}
