use super::{theme::*, *};

impl Assistant {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        if self.report_open {
            let close = modal(
                ctx,
                Id::unique("summary"),
                "Report details",
                Some("Close"),
                |ui| {
                    ui.label(
                        RichText::new(&self.table.title)
                            .font(serif(20.))
                            .color(PAPER),
                    );
                    ui.add(Label::new(&self.table.summary).selectable(true));
                    for note in &self.table.notes {
                        ui.add(Label::new(note).selectable(true));
                    }
                    if ui.button("Copy summary").clicked() {
                        let mut text = vec![self.table.title.as_str(), self.table.summary.as_str()];
                        text.extend(self.table.notes.iter().map(String::as_str));
                        ctx.copy_text(text.join("\n"));
                    }
                },
            );
            self.report_open = !close;
        }
        if self.choose {
            let mut selected = false;
            let close = modal(
                ctx,
                Id::unique("choose-league"),
                "Choose a league",
                Some("Cancel"),
                |ui| {
                    ui.label("Use the name shown in the game.");
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.new_league)
                            .desired_width(f32::INFINITY)
                            .hint_text("League name"),
                    );
                    identify(&edit, "New league name");
                    let valid = crate::trade::league(self.new_league.trim());
                    selected = ui
                        .add_enabled(valid.is_ok(), primary("Use league"))
                        .clicked()
                        || valid.is_ok()
                            && edit.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter));
                    if !self.new_league.is_empty()
                        && let Err(error) = valid
                    {
                        ui.colored_label(AMBER, error.to_string());
                    }
                },
            );
            if close {
                self.choose = false;
            } else if selected {
                self.set_league(ctx, self.new_league.trim().to_owned())
            }
        }
        if self.row.is_some() {
            self.details(ctx)
        }
        if self.comparison.is_some() {
            self.version_dialog(ctx)
        }
    }
    fn error_notice(&self, ui: &mut Ui) {
        if let Some(Err(message)) = &self.notice {
            ui.colored_label(BAD, message);
        }
    }
    fn details(&mut self, ctx: &Context) {
        let Some(row) = self.row.clone() else { return };
        let mut url = None;
        let mut save = false;
        let mut craft = false;
        let close = modal(
            ctx,
            Id::unique("item-details"),
            "Item details",
            Some("Close"),
            |ui| {
                ui.label(
                    RichText::new(&row.cells[0].text)
                        .font(serif(20.))
                        .color(PAPER),
                );
                if matches!(
                    self.page,
                    Page::Bases | Page::History | Page::Quick | Page::Upgrade
                ) {
                    craft = ui
                        .add_enabled(!self.busy, primary("Plan craft"))
                        .on_hover_text("Open a copy on the Crafting page")
                        .clicked();
                }
                ui.add(Label::new(&row.detail).selectable(true));
                for note in &row.warnings {
                    ui.colored_label(AMBER, note);
                }
                if !row.original.is_empty() {
                    ui.separator();
                    for b in &row.original {
                        let samples = b.sample.map(|n| n.to_string()).unwrap_or("unknown".into());
                        ui.label(format!(
                            "{} {} · {samples} samples",
                            crate::price::display(b.median),
                            crate::price::unit(&b.unit)
                        ));
                    }
                }
                let text = self
                    .table
                    .columns
                    .iter()
                    .zip(&row.cells)
                    .map(|(column, cell)| format!("{}  ·  {}", column.title, cell.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.collapsing("All row values", |ui| {
                    ui.add(Label::new(&text).selectable(true));
                });
                if ui.button("Copy row and details").clicked() {
                    ctx.copy_text(format!("{text}\n{}", row.detail));
                }
                if let Some(search) = &row.search {
                    ui.separator();
                    ui.label(
                        RichText::new("Instant Buyout")
                            .color(TEAL)
                            .font(strong(15.)),
                    );
                    ui.label(
                        "Open a search to review current listings. A link does not confirm stock.",
                    );
                    if search.engine.is_some() {
                        ui.label("The modifier search uses Exiled Exchange 2 filters built into this app.");
                    }
                    ui.horizontal_wrapped(|ui| {
                        let label = if search.engine.is_some() {
                            "Modifier search ↗"
                        } else {
                            "Exact search ↗"
                        };
                        if ui.button(label).clicked() {
                            url = Some(search.url.clone())
                        }
                        if let Some(link) = &search.exact_url
                            && ui.button("Exact base ↗").clicked()
                        {
                            url = Some(link.clone())
                        }
                        if let Some(link) = &search.broader_url
                            && ui.button("Broader ↗").clicked()
                        {
                            url = Some(link.clone())
                        }
                    });
                    if self.table.can_save {
                        if self.sample.is_none() && ui.button("Save reviewed asks").clicked() {
                            self.sample = Some(SampleForm::default())
                        }
                        if let Some(form) = &mut self.sample {
                            save = form.edit(ui, search, !self.busy);
                        }
                    }
                }
                self.error_notice(ui);
            },
        );
        if close {
            self.row = None;
            self.sample = None;
            return;
        }
        if craft {
            self.plan_row(ctx, &row);
            return;
        }
        if let Some(link) = url {
            self.open_trade(ctx, link)
        }
        if save && let Some(form) = &self.sample {
            match form.observation(&self.league) {
                Ok(o) => self.job(ctx, move |home| {
                    let at = storage::now();
                    o.validate(at)?;
                    crate::price::record(&storage::open(&home, true)?, &o, at)?;
                    Ok(Reply::Recorded)
                }),
                Err(e) => self.notice = Some(Err(e.to_string())),
            }
        }
    }
    fn version_dialog(&mut self, ctx: &Context) {
        let Some(c) = self.comparison.clone() else {
            return;
        };
        let mut report = false;
        let mut forget = false;
        let mut swap = false;
        let ids = [c.before.loot_id.unwrap(), c.after.loot_id.unwrap()];
        let close = modal(
            ctx,
            Id::unique("version-review"),
            "Compare versions",
            Some("Close"),
            |ui| {
                ui.label(
                    RichText::new(format!("{}   #{} → #{}", c.before.name, ids[0], ids[1]))
                        .font(serif(20.))
                        .color(PAPER),
                );
                ui.label("Matching text cannot prove these copies came from the same item.");
                if c.rules_changed {
                    ui.colored_label(
                        AMBER,
                        "The grading preferences changed between observations.",
                    );
                }
                if let Some(delta) = c.points_delta {
                    ui.label(format!("Grade change {delta:+.2} points"));
                }
                ui.separator();
                for line in &c.rolls_removed {
                    ui.colored_label(BAD, format!("Removed    {line}"));
                }
                for line in &c.rolls_added {
                    ui.colored_label(TEAL, format!("Added    {line}"));
                }
                if c.rolls_added.is_empty() && c.rolls_removed.is_empty() {
                    ui.label("No change in socket-free rolls.");
                }
                ui.separator();
                ui.label(
                    "Optional crafting report. Recording a cost leaves the balance unchanged.",
                );
                if let Some(cost) = c.spent_ex {
                    ui.label(format!("Reported cost {cost} Ex"));
                    forget = ui.button("Remove cost report").clicked();
                } else {
                    ui.horizontal(|ui| {
                        let cost = ui.add(
                            TextEdit::singleline(&mut self.spending)
                                .desired_width(112.)
                                .hint_text("Cost in Ex"),
                        );
                        identify(&cost, "Crafting cost in Ex");
                        report = ui.button("Report cost").clicked();
                        swap = ui.button("Swap order").clicked();
                    });
                }
                self.error_notice(ui);
            },
        );
        if close {
            self.comparison = None;
            return;
        }
        if report {
            match self.spending.trim().parse() {
                Ok(n) => self.compare(ctx, ids, history::Spending::Report(n)),
                Err(_) => self.notice = Some(Err("Enter a non-negative whole number.".into())),
            }
        } else if forget {
            self.compare(ctx, ids, history::Spending::Forget)
        } else if swap {
            self.compare(ctx, [ids[1], ids[0]], history::Spending::Show)
        }
    }
}

impl SampleForm {
    fn edit(&mut self, ui: &mut Ui, search: &crate::trade::filters::Search, enabled: bool) -> bool {
        #[derive(PartialEq)]
        enum Scope {
            Matching,
            Broader,
            Base,
        }
        let mut scope = if self.broader {
            Scope::Broader
        } else if self.key != search.key && search.exact_key.as_deref() == Some(&self.key) {
            Scope::Base
        } else {
            Scope::Matching
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut scope, Scope::Matching, "Matching");
            if search.broader_url.is_some() {
                ui.selectable_value(&mut scope, Scope::Broader, "Broader");
            }
            if search.exact_key.as_ref().is_some_and(|k| k != &search.key) {
                ui.selectable_value(&mut scope, Scope::Base, "Exact base");
            }
        });
        let (key, link) = match scope {
            Scope::Matching => (&search.key, Some(&search.url)),
            Scope::Base => (
                search.exact_key.as_ref().unwrap_or(&search.key),
                search.exact_url.as_ref(),
            ),
            Scope::Broader => (&search.key, search.broader_url.as_ref()),
        };
        if self.key != *key || self.broader != (scope == Scope::Broader) {
            *self = Self {
                key: key.clone(),
                broader: scope == Scope::Broader,
                url: link.cloned().unwrap_or_default(),
                ..Default::default()
            };
        }
        ui.label("Official share link for the reviewed search");
        let link = ui.add(TextEdit::singleline(&mut self.url).desired_width(f32::INFINITY));
        identify(&link, "Official trade link");
        ui.label("Asks in original currencies");
        let asks = ui.add(
            TextEdit::singleline(&mut self.asks)
                .hint_text("ex=3 ex=4 ex=4")
                .desired_width(f32::INFINITY),
        );
        identify(&asks, "Asking prices in original currencies");
        ui.horizontal_wrapped(|ui| {
            let matches = ui.add(
                TextEdit::singleline(&mut self.matches)
                    .desired_width(140.)
                    .hint_text("Matches"),
            );
            identify(&matches, "Number of matches");
            let fee = ui.add(
                TextEdit::singleline(&mut self.fee)
                    .desired_width(140.)
                    .hint_text("Gold fee"),
            );
            identify(&fee, "Gold fee");
        });
        let stamp = ui.add(
            TextEdit::singleline(&mut self.stamp)
                .hint_text("ISO time with zone, or leave blank for now")
                .desired_width(f32::INFINITY),
        );
        identify(&stamp, "Observation time");
        ui.add_enabled(enabled, primary("Save observation"))
            .clicked()
    }
}
