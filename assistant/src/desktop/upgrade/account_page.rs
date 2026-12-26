//! Character selection, sign-in and imports are available even before a league is chosen.
use super::*;

impl Assistant {
    pub(in crate::desktop) fn account_page(&mut self, parent: &mut Ui, area: Rect) {
        let mut ui = parent.new_child(UiBuilder::new().id_salt("account-page").max_rect(area));
        ui.set_clip_rect(parent.clip_rect().intersect(area));
        ui.spacing_mut().item_spacing = vec2(10., 10.);
        ScrollArea::vertical()
            .id_salt("account-scroll")
            .auto_shrink([false, false])
            .show(&mut ui, |ui| {
                if self.upgrade.launch_pending() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        if self.upgrade.launch.cancelling {
                            ui.label("Cancelling launch sync…");
                        } else {
                            ui.label("Checking the last character for launch sync…");
                            if ui.button("Cancel").clicked() {
                                self.upgrade.cancel_launch();
                            }
                        }
                    });
                    return;
                }
                let Some(account) = self.upgrade.account.clone() else {
                    if self.busy {
                        ui.spinner();
                    } else if ui.button("Reload Account").clicked() {
                        self.load_characters(ui.ctx());
                    }
                    return;
                };
                section(ui, "Saved character", |ui| {
                    self.saved_character(ui, &account);
                    self.sync_preference(ui, &account);
                });
                if self.page != Page::Account {
                    return;
                }
                section(ui, "Path of Exile", |ui| self.login_controls(ui, &account));
                reveal_focus(ui);
            });
    }

    fn sync_preference(&mut self, ui: &mut Ui, account: &Account) {
        ui.separator();
        let prefs = &self.upgrade.preferences;
        let mut enabled = prefs.sync_on_launch;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.busy,
                    Checkbox::new(&mut enabled, "Sync last character on launch"),
                )
                .changed()
            {
                let name = self
                    .upgrade
                    .current()
                    .filter(|_| enabled)
                    .map(|s| s.name.clone());
                self.save_preferences(ui.ctx(), name, Some(enabled));
            }
            let prefs = &self.upgrade.preferences;
            let hint = if !enabled {
                "Requires a saved sign-in and a linked character.".into()
            } else if !account.remembered() {
                "A saved Windows sign-in is required.".into()
            } else if let Some(last) = &prefs.last {
                if self
                    .upgrade
                    .current()
                    .is_some_and(|s| prefs.matches(&s.league, &s.name) && !s.linked)
                {
                    "Local builds stay offline. Select a linked character to sync.".into()
                } else {
                    format!("Last selected · {} · {}", last.name, last.league)
                }
            } else {
                "Save a linked character to start syncing.".into()
            };
            ui.colored_label(MUTED, hint);
        });
        if let Some(status) = &self.upgrade.launch.status {
            match status {
                Ok(text) => ui.colored_label(TEAL, text),
                Err(text) => ui.colored_label(AMBER, text),
            };
        }
    }

    fn save_preferences(&mut self, ctx: &Context, name: Option<String>, enabled: Option<bool>) {
        let league = self.league.clone();
        self.upgrade.cancel();
        // Navigation can discard a worker's reply. Make the selection available
        // to Upgrade Check and Crafting immediately, even during the local save.
        if let Some(name) = &name
            && self.upgrade.name != *name
        {
            self.upgrade.name.clone_from(name);
            self.upgrade.pick();
        }
        self.job(ctx, move |home| {
            let mut db = storage::open(&home, true)?;
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut prefs = Preferences::load(&tx)?;
            if let Some(name) = name {
                snapshots::require(&tx, &league, &name)?;
                prefs.select(&league, &name);
            }
            if let Some(enabled) = enabled {
                prefs.sync_on_launch = enabled;
            }
            prefs.save(&tx)?;
            tx.commit()?;
            reply(Answer::Preferences(prefs))
        })
    }

    fn saved_character(&mut self, ui: &mut Ui, account: &Account) {
        if self.upgrade.summaries.is_empty() {
            ui.label(if self.league.is_empty() {
                "Choose a character from any league below, or try the Practice sample."
            } else {
                "No characters saved in this league. Preview a character before saving it."
            });
            self.offline_sample_button(ui);
            return;
        }

        ui.horizontal_wrapped(|ui| {
            let u = &mut self.upgrade;
            let name = u.name.clone();
            let mut chosen = None;
            let selector = ui
                .add_enabled_ui(!self.busy, |ui| {
                    ComboBox::from_id_salt("saved-character")
                        .width((ui.available_width() - 355.).clamp(196., 350.))
                        .wrap_mode(TextWrapMode::Truncate)
                        .selected_text(&name)
                        .show_ui(ui, |ui| {
                            for s in &u.summaries {
                                let text = format!("{} · {} · Level {}", s.name, s.class, s.level);
                                if ui.selectable_label(name == s.name, text).clicked() {
                                    chosen = Some(s.name.clone());
                                }
                            }
                        })
                        .response
                })
                .inner
                .on_hover_text(&name);
            identify(&selector, &format!("Saved character · {name}"));
            if chosen.is_some() {
                self.save_preferences(ui.ctx(), chosen, None);
                return;
            }
            let Some(s) = u.current() else { return };
            let sync = s.linked && account.linked();
            let undo = s.undo;
            if ui
                .add_enabled(!self.busy && sync, primary("Sync character"))
                .on_disabled_hover_text(
                    "Select a saved Path of Exile character and sign in to sync.",
                )
                .clicked()
            {
                self.update_selected(ui.ctx(), false);
            }
            if ui
                .add_enabled(!self.busy && undo, Button::new("Undo"))
                .clicked()
            {
                self.update_selected(ui.ctx(), true);
            }
            if ui
                .add_enabled(!self.busy, Button::new("Upgrade Check"))
                .clicked()
            {
                self.switch(ui.ctx(), Page::Upgrade);
            }
        });
        if let Some(s) = self.upgrade.current() {
            let open = ui
                .horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · Level {} · {}",
                        s.class,
                        s.level,
                        s.origin.label()
                    ));
                    let stamp = storage::timestamp(s.synced)
                        .replace('T', " ")
                        .replace('Z', " UTC");
                    ui.colored_label(MUTED, stamp);
                    let (title, color) = if !s.conflicts.is_empty() {
                        (format!("Review slots ({})", s.conflicts.len()), AMBER)
                    } else if !s.warnings.is_empty() {
                        (format!("Review notes ({})", s.warnings.len()), AMBER)
                    } else {
                        ("Snapshot details".into(), TEAL)
                    };
                    let details = ui.button(RichText::new(&title).color(color));
                    identify(&details, &format!("Saved snapshot details · {title}"));
                    details.clicked()
                })
                .inner;
            if open && self.page == Page::Account {
                self.upgrade.details = true;
            }
        }
    }

    fn login_controls(&mut self, ui: &mut Ui, account: &Arc<Account>) {
        if self.busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label("Waiting for authorization or validating the build…");
                if ui.button("Cancel").clicked() {
                    self.upgrade.cancel();
                    self.invalidate();
                }
            });
            return;
        }

        let problem = account.credential_problem();
        let mut sign_out = false;
        if account.linked() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(TEAL, "Signed in");
                if account.remembered() {
                    ui.label("Sign-in saved for this Windows user.");
                } else {
                    ui.colored_label(AMBER, "This sign-in will end when you close the app.");
                }
            });
            ui.horizontal_wrapped(|ui| {
                let action = if self.upgrade.roster.is_some() {
                    "Refresh roster"
                } else {
                    "Load characters"
                };
                if ui.button(action).clicked() {
                    self.link_or_refresh(ui.ctx(), false);
                }
                sign_out = ui.button("Sign out").clicked();
            });
            if let Some(roster) = &self.upgrade.roster {
                ui.label("Choose a character to preview. Your saved build stays unchanged until you save.");
                if let Some(member) = show_members(ui, roster, !self.busy) {
                    self.import_member(ui.ctx(), member);
                }
            }
        } else {
            if self.upgrade.roster.is_some() {
                ui.colored_label(AMBER, "This session ended. Sign in again to sync.");
            }
            if show_consent(ui, account.available()) {
                self.upgrade.roster = None;
                self.link_or_refresh(ui.ctx(), true);
            }
            if problem.is_some() {
                sign_out = ui.button("Forget saved login").clicked();
            }
            if !self.upgrade.summaries.is_empty() {
                self.offline_sample_button(ui);
            }
        }
        if let Some(issue) = problem {
            ui.colored_label(AMBER, issue.to_string());
        }
        if sign_out {
            self.upgrade.cancel();
            self.upgrade.roster = None;
            let account = account.clone();
            self.job(ui.ctx(), move |_| {
                account.sign_out().map_err(|error| {
                    anyhow::anyhow!(
                        "Signed out of this window. Could not clear the saved login. {error}"
                    )
                })?;
                Ok(Reply::Message(
                    "Signed out. Saved builds are available offline.".into(),
                ))
            });
        }
    }

    fn offline_sample_button(&mut self, ui: &mut Ui) {
        if !ui
            .add_enabled(!self.busy, Button::new("Preview offline sample"))
            .on_hover_text("Synthetic Ranger · Practice league · no network access")
            .clicked()
        {
            return;
        }
        let engine = self.upgrade.engine.clone();
        self.job(ui.ctx(), move |home| {
            let raw: serde_json::Value =
                serde_json::from_str(include_str!("../../../fixtures/complete.json"))?;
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
    }

    pub(in crate::desktop) fn character_dialog(&mut self, ctx: &Context) {
        if self.page != Page::Account {
            return;
        }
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
                        ui.label("Undo is available in Account.");
                    }
                })
            });
            return;
        }
        if !self.upgrade.reviewing() {
            return;
        }
        let mut save = false;
        let mut back = false;
        let title = if self.upgrade.read_only.is_some() {
            "Character details · Read only"
        } else {
            "Review this snapshot"
        };
        let close = modal(
            ctx,
            Id::unique("character-preview"),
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
                }
                if let Some(Err(message)) = &self.notice {
                    ui.colored_label(BAD, message);
                }
                if self.busy {
                    ui.spinner();
                }
            },
        );
        if close || back {
            self.upgrade.cancel();
            self.upgrade.preview = None;
            self.upgrade.read_only = None;
            self.invalidate();
        } else if save {
            self.save_preview(ctx);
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
fn show_consent(ui: &mut Ui, enabled: bool) -> bool {
    ui.label("Read your PoE2 characters and import one complete build. You choose which snapshot to save.");
    ui.separator();
    ui.label("GGG opens in your system browser and may warn that it cannot verify this public Path of Building client. Check the address and the requested character permission before approving.");
    ui.colored_label(TEAL, "Character read access only · account:characters");
    ui.label(
        "Windows Credential Manager remembers this login on this PC. Sign out to remove it. Saved builds stay available offline.",
    );
    if !enabled {
        ui.colored_label(AMBER, crate::account::Failure::Registration.to_string());
    }
    ui.add_enabled(
        enabled,
        primary("Sign in with Path of Exile").min_size(vec2(238., 35.)),
    )
    .clicked()
}
