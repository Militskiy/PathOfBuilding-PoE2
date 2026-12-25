use super::{theme::*, *};

impl Assistant {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.choose = false;
            self.engine_dialog = false;
            self.row = None;
            self.sample = None;
            self.comparison = None;
        }
        if self.choose {
            let mut selected = false;
            Window::new("Choose a league")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.choose)
                .show(ctx, |ui| {
                    ui.label("Use the name shown in the game.");
                    let edit = ui.text_edit_singleline(&mut self.new_league);
                    selected = ui.button("Use league").clicked()
                        || edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
            if selected {
                self.set_league(ctx, self.new_league.trim().to_owned())
            }
        }
        if self.engine_dialog {
            Window::new("PoB2 calculator")
                .collapsible(false)
                .open(&mut self.engine_dialog)
                .show(ctx, |ui| {
                    ui.label("The calculator runs only for build calculations.");
                    ui.label("Quick Loot and Loot History work offline without it.");
                });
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
        let mut open = true;
        let mut url = None;
        let mut save = false;
        Window::new("Item details").anchor(Align2::CENTER_CENTER,Vec2::ZERO).default_height(610.).fade_in(false).open(&mut open).collapsible(false).default_width(512.).vscroll(true).show(ctx,|ui|{
            ui.label(RichText::new(&row.cells[0].text).font(serif(20.)).color(PAPER));
            ui.add(Label::new(&row.detail).selectable(true));
            for note in &row.warnings{ui.colored_label(AMBER,note);}
            if !row.original.is_empty(){
                ui.separator();
                for b in &row.original{ui.label(format!("{} {} · {} samples",crate::price::display(b.median),crate::price::unit(&b.unit),b.sample.map(|n|n.to_string()).unwrap_or("unknown".into())));}
            }
            if let Some(s)=&row.search{
                ui.separator();
                ui.label(RichText::new("Instant Buyout").color(TEAL).font(strong(15.)));
                ui.label("Open a search to review current listings. Prices are never fetched automatically.");
                ui.horizontal_wrapped(|ui|{
                    if ui.button(if s.engine.is_some(){"EE2 search ↗"}else{"Exact search ↗"}).clicked(){url=Some(s.url.clone())}
                    if let Some(exact)=&s.exact_url&&ui.button("Exact base ↗").clicked(){url=Some(exact.clone())}
                    if let Some(wider)=&s.broader_url&&ui.button("Broader ↗").clicked(){url=Some(wider.clone())}
                });
                if self.table.can_save{
                    if self.sample.is_none()&&ui.button("Save reviewed asks").clicked(){self.sample=Some(SampleForm::default())}
                    if let Some(form)=&mut self.sample{
                        let mut scope=0u8;
                        if form.broader{scope=1}else if form.key!=s.key&&s.exact_key.as_deref()==Some(&form.key){scope=2}
                        ui.horizontal_wrapped(|ui|{
                            ui.selectable_value(&mut scope,0,"Matching");
                            if s.broader_url.is_some(){ui.selectable_value(&mut scope,1,"Broader");}
                            if s.exact_key.as_ref().is_some_and(|k|k!=&s.key){ui.selectable_value(&mut scope,2,"Exact base");}
                        });
                        let key=if scope==2{s.exact_key.as_ref().unwrap_or(&s.key)}else{&s.key};
                        if form.key!=*key||form.broader!=(scope==1){
                            form.key=key.clone();form.broader=scope==1;
                            form.url=match scope{1=>s.broader_url.clone(),2=>s.exact_url.clone(),_=>Some(s.url.clone())}.unwrap_or_default();
                            form.asks.clear();form.matches.clear();form.fee.clear();
                        }
                        ui.label("Official share link for the reviewed search");
                        ui.add(TextEdit::singleline(&mut form.url).desired_width(f32::INFINITY));
                        ui.label("Asks in original currencies");
                        ui.add(TextEdit::singleline(&mut form.asks).hint_text("ex=3 ex=4 ex=4").desired_width(f32::INFINITY));
                        ui.horizontal(|ui|{
                            ui.add(TextEdit::singleline(&mut form.matches).desired_width(140.).hint_text("Matches"));
                            ui.add(TextEdit::singleline(&mut form.fee).desired_width(140.).hint_text("Gold fee"));
                        });
                        ui.add(TextEdit::singleline(&mut form.stamp).hint_text("ISO time with zone, or leave blank for now").desired_width(f32::INFINITY));
                        save=ui.add_enabled(!self.busy,Button::new("Save observation")).clicked();
                    }
                }
            }
            self.error_notice(ui);
        });
        if !open {
            self.row = None;
            self.sample = None;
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
        let mut open = true;
        let mut report = false;
        let mut forget = false;
        let mut swap = false;
        let ids = [c.before.loot_id.unwrap(), c.after.loot_id.unwrap()];
        Window::new("Compare versions")
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fade_in(false)
            .open(&mut open)
            .collapsible(false)
            .default_width(510.)
            .vscroll(true)
            .show(ctx, |ui| {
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
                        ui.add(
                            TextEdit::singleline(&mut self.spending)
                                .desired_width(112.)
                                .hint_text("Cost in Ex"),
                        );
                        report = ui.button("Report cost").clicked();
                        swap = ui.button("Swap order").clicked();
                    });
                }
                self.error_notice(ui);
            });
        if !open {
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
