use super::{theme::*, *};

pub(super) fn choice<T: PartialEq + Clone>(
    ui: &mut Ui,
    r: Rect,
    id: &str,
    selected: &mut T,
    options: &[(T, String)],
    empty: &str,
) -> bool {
    let old = selected.clone();
    let text = options
        .iter()
        .find(|(k, _)| k == selected)
        .map(|(_, n)| n.as_str())
        .unwrap_or(empty);
    let mut group = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::left_to_right(Align::Center)),
    );
    ComboBox::from_id_salt(id)
        .width(r.width())
        .wrap_mode(TextWrapMode::Truncate)
        .selected_text(text)
        .show_ui(&mut group, |ui| {
            for (key, value) in options {
                ui.selectable_value(selected, key.clone(), value);
            }
        })
        .response
        .on_hover_text(text);
    *selected != old
}
pub(super) fn field(ui: &mut Ui, r: Rect, name: &str) {
    label(
        ui.painter(),
        r.left_top() + vec2(0., -15.),
        name,
        strong(11.),
        MUTED,
    );
}
pub(super) fn text_input(
    ui: &mut Ui,
    r: Rect,
    id: &str,
    value: &mut String,
    hint: &str,
) -> Response {
    ui.put(
        r,
        TextEdit::singleline(value)
            .id_salt(id)
            .margin(vec2(9., 6.))
            .hint_text(hint)
            .desired_width(r.width()),
    )
}
pub(super) fn card(ui: &mut Ui, r: Rect) {
    ui.painter().rect_filled(r, 5, PANEL);
    stroke(ui.painter(), r, 5, LINE);
}
impl Assistant {
    pub(super) fn panels(&mut self, ui: &mut Ui) {
        let s = ui.max_rect();
        let sidebar = if s.width() < 1010. {
            186.
        } else if s.width() < 1140. {
            205.
        } else {
            234.
        };
        let height = if s.height() < 740. { 124. } else { 161. };
        let pad = if s.width() < 1140. { 16. } else { 26. };
        ui.painter().rect_filled(s, 0, BG);
        let rail = rect(s.left(), s.top(), sidebar, s.height());
        let banner = rect(rail.right(), s.top(), s.width() - sidebar, height);
        self.rail(ui, rail);
        self.header(ui, banner, pad);
        let x = banner.left() + pad;
        let width = (banner.width() - pad * 2.).max(200.);
        let mut y = banner.bottom() + 16.;
        if let Some(message) = &self.notice {
            let text = message.as_ref().map_or_else(|v| v.as_str(), |v| v.as_str());
            let col = if message.is_ok() { TEAL } else { BAD };
            let area = rect(x, y, width, 36.);
            ui.painter().rect_filled(area, 4, col.gamma_multiply(0.10));
            ui.put(
                area.shrink2(vec2(12., 0.)).with_max_x(area.right() - 44.),
                Label::new(RichText::new(text).color(col)).truncate(),
            )
            .on_hover_text(text);
            if button(
                ui,
                rect(area.right() - 32., y + 4., 26., 28.),
                "clear-notice",
                "×",
                false,
                true,
            ) {
                self.notice = None
            }
            y += 46.;
        }
        if self.league.is_empty() {
            self.no_league(ui, rect(x, y, width, (s.bottom() - y - pad).max(100.)));
            return;
        }
        let size = match self.page {
            Page::Quick
                if matches!(self.form.feed, Feed::File | Feed::Batch | Feed::Last)
                    || width < 740. =>
            {
                139.
            }
            Page::Upgrade => 134.,
            _ => 90.,
        };
        let r = rect(x, y, width, size);
        card(ui, r);
        match self.page {
            Page::Quick => self.quick_controls(ui, r),
            Page::History => self.history_controls(ui, r),
            Page::Upgrade => self.upgrade_controls(ui, r),
            _ => label(
                ui.painter(),
                r.left_center() + vec2(18., 0.),
                "This tool requires a later milestone.",
                body(15.),
                MUTED,
            ),
        }
        y += size + 16.;
        self.results(ui, rect(x, y, width, (s.bottom() - y - pad).max(100.)));
    }
    fn rail(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, RAIL);
        line(&p, r.right_top(), r.right_bottom(), rgb(69, 57, 42));
        let x = r.left();
        let y = r.top();
        let compact = r.height() < 700.;
        crest(&p, pos2(x + 42., y + 48.), 1.16);
        label(&p, pos2(x + 79., y + 37.), "PoE2", serif(27.), PAPER);
        label(
            &p,
            pos2(x + 79., y + 63.),
            "A S S I S T A N T",
            strong(11.),
            GOLD,
        );
        line(
            &p,
            pos2(x + 19., y + 95.),
            pos2(r.right() - 19., y + 95.),
            rgb(67, 56, 42),
        );
        diamond(&p, pos2(r.center().x, y + 95.), 3.8, BRASS, GOLD);
        let mut row = y + 117.;
        for (i, page) in Page::ALL.into_iter().enumerate() {
            if i == 0 || i == 3 {
                if i == 3 {
                    row += if compact { 12. } else { 23. };
                }
                label(
                    &p,
                    pos2(x + 23., row),
                    if i == 0 { "WORKSPACE" } else { "MARKET" },
                    strong(11.),
                    MUTED,
                );
                row += 21.;
            }
            let area = rect(
                x + 11.,
                row,
                r.width() - 22.,
                if compact { 37. } else { 42. },
            );
            let response = click(ui, area, ("navigation", page));
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, page.title()));
            let selected = self.page == page;
            let hover = response.hovered() || response.has_focus();
            if selected {
                p.rect_filled(area, 4, rgb(48, 41, 31));
                stroke(&p, area, 4, rgb(89, 69, 45));
                p.rect_filled(
                    rect(area.left(), row + 7., 3., area.height() - 14.),
                    1,
                    GOLD,
                );
                if r.width() > 204. {
                    diamond(&p, area.right_center() - vec2(16., 0.), 3., GOLD, GOLD);
                }
            } else if hover {
                p.rect_filled(area, 4, rgb(30, 34, 37));
            }
            if response.has_focus() {
                stroke(&p, area, 4, TEAL)
            }
            let small = r.width() < 200.;
            icon(
                &p,
                page,
                pos2(x + if small { 29. } else { 36. }, area.center().y),
                if selected { GOLD } else { MUTED },
            );
            let size = if page == Page::Exchange && r.width() < 220. {
                12.5
            } else if small {
                14.
            } else {
                15.
            };
            label(
                &p,
                pos2(x + if small { 48. } else { 58. }, area.center().y - 1.),
                page.title(),
                strong(size),
                if selected {
                    GOLD
                } else if hover {
                    PAPER
                } else {
                    TEXT
                },
            );
            if response.clicked() {
                self.switch(ui.ctx(), page)
            }
            row += area.height() + 4.;
        }
        self.cache_summary(ui, rect(x + 14., r.bottom() - 168., r.width() - 28., 148.));
    }
    fn cache_summary(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter();
        let start = r.left() + 13.;
        let y = r.top();
        p.rect_filled(r, 5, rgb(22, 26, 28));
        stroke(p, r, 5, rgb(65, 61, 51));
        label(p, pos2(start, y + 21.), "MARKET CACHE", strong(11.), MUTED);
        p.circle_filled(pos2(r.right() - 17., y + 21.), 4., AMBER);
        label(
            p,
            pos2(start, y + 48.),
            "Never refreshed",
            strong(15.),
            TEXT,
        );
        label(
            p,
            pos2(start, y + 72.),
            "Local prices only",
            body(13.),
            MUTED,
        );
        if button(
            ui,
            rect(start, y + 97., r.width() - 26., 36.),
            "cache-rail",
            "Market cache",
            false,
            true,
        ) {
            self.switch(ui.ctx(), Page::Cache)
        }
    }
    fn header(&mut self, ui: &mut Ui, r: Rect, pad: f32) {
        let p = ui.painter().clone();
        let fraction = (r.height() * self.banner.aspect_ratio() / r.width()).min(1.0);
        let top = (1. - fraction) * 0.41;
        p.image(
            self.banner.id(),
            r,
            rect(0., top, 1., fraction),
            Color32::WHITE,
        );
        line(&p, r.left_bottom(), r.right_bottom(), BRASS);
        let x = r.left() + pad + 2.;
        let y = r.top() + if r.height() > 140. { 17. } else { 10. };
        label(&p, pos2(x, y + 17.), "LEAGUE", strong(11.), GOLD);
        let title_y = r.bottom() - if r.height() > 140. { 69. } else { 56. };
        label(
            &p,
            pos2(x, title_y),
            self.page.title(),
            serif(if r.height() > 140. { 37. } else { 31. }),
            PAPER,
        );
        label(
            &p,
            pos2(x, r.bottom() - if r.height() > 140. { 27. } else { 20. }),
            self.page.subtitle(),
            body(15.),
            rgb(197, 199, 190),
        );
        let mut selected = self.league.clone();
        let mut choices: Vec<_> = self
            .leagues
            .iter()
            .map(|n| (n.clone(), n.clone()))
            .collect();
        for n in ["Standard", "Hardcore"] {
            if !self.leagues.iter().any(|k| k == n) {
                choices.push((n.into(), n.into()))
            }
        }
        choices.push((String::new(), "Choose another league…".into()));
        let area = rect(x + 58., y, 238f32.min(r.width() - pad * 2. - 418.), 34.);
        if choice(
            ui,
            area,
            "league",
            &mut selected,
            &choices,
            "Choose a league",
        ) {
            if selected.is_empty() {
                self.choose = true
            } else {
                self.set_league(ui.ctx(), selected)
            }
        }
        if self.page == Page::Upgrade
            && button(
                ui,
                rect(area.right() + 10., y, 142., 34.),
                "add",
                "+ Add character",
                false,
                !self.busy,
            )
        {
            self.open_character()
        }
        if button(
            ui,
            rect(r.right() - pad - 198., y, 198., 34.),
            "engine",
            "PoB2 calculator",
            false,
            true,
        ) {
            self.engine_dialog = true
        }
    }
    fn no_league(&mut self, ui: &mut Ui, r: Rect) {
        card(ui, r);
        let p = ui.painter().clone();
        let x = r.left() + 28.;
        let y = r.top() + 36.;
        label(&p, pos2(x, y), "Choose your league", serif(25.), PAPER);
        label(
            &p,
            pos2(x, y + 37.),
            "Check drops offline. Enter your league exactly as it appears in the game.",
            body(15.),
            TEXT,
        );
        let input = rect(x, y + 75., (r.width() - 250.).min(385.), 36.);
        let response = text_input(ui, input, "new-league", &mut self.new_league, "League name");
        let submit = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if button(
            ui,
            rect(input.right() + 12., input.top(), 147., 36.),
            "start",
            "Use league",
            true,
            !self.new_league.trim().is_empty(),
        ) || submit
        {
            self.set_league(ui.ctx(), self.new_league.trim().into());
        }
        label(
            &p,
            pos2(x, y + 153.),
            "Nothing is read from clipboard history until you press Check drops.",
            body(14.),
            MUTED,
        );
    }
    fn quick_controls(&mut self, ui: &mut Ui, r: Rect) {
        let x = r.left() + 18.;
        let y = r.top() + 38.;
        let edge = r.right() - 18.;
        let small = r.width() < 740.;
        let action = if small {
            rect(edge - 145., y + 48., 145., 36.)
        } else {
            rect(edge - 151., y - 2., 151., 38.)
        };
        let width = ((if small { edge } else { action.left() - 12. }) - x - 24.) / 3.;
        let a = rect(x, y, width, 34.);
        let b = a.translate(vec2(width + 12., 0.));
        let c = b.translate(vec2(width + 12., 0.));
        field(ui, a, "SOURCE");
        field(ui, b, "LOOT HISTORY");
        field(ui, c, "INSTANT BUYOUT");
        let old = self.form.clone();
        let mut changed = choice(
            ui,
            a,
            "feed",
            &mut self.form.feed,
            &[
                (Feed::History, "Clipboard history".into()),
                (Feed::Last, "Last N copies".into()),
                (Feed::File, "Item file".into()),
                (Feed::Batch, "Pending batch".into()),
                (Feed::Recent, "Recent drops".into()),
            ],
            "",
        );
        if self.form.feed == Feed::Recent {
            changed |= text_input(ui, b, "recent", &mut self.form.last, "Last 25").changed();
        } else {
            changed |= choice(
                ui,
                b,
                "save",
                &mut self.form.save,
                &[
                    (Save::New, "Save new items".into()),
                    (Save::All, "Regrade all & save".into()),
                    (Save::ReadOnly, "Read only".into()),
                    (Save::Private, "Private".into()),
                ],
                "",
            );
        }
        changed |= choice(
            ui,
            c,
            "prices",
            &mut self.form.prices,
            &[
                (Prices::Local, "Local prices only".into()),
                (Prices::Prepare, "Prepare rare searches".into()),
                (Prices::All, "Prepare all searches".into()),
                (Prices::Disabled, "No prices or links".into()),
            ],
            "",
        );
        if old.feed != self.form.feed {
            self.form.last.clear();
        }
        if r.height() > 100. {
            let end = if small { action.left() - 12. } else { edge };
            let line = rect(x, y + 48., end - x, 34.);
            match self.form.feed {
                Feed::File => {
                    changed |= text_input(
                        ui,
                        line,
                        "file",
                        &mut self.form.path,
                        "Path to a UTF-8 item file or JSON array",
                    )
                    .changed()
                }
                Feed::Batch => {
                    changed |=
                        text_input(ui, line, "batch", &mut self.form.batch, "Pending batch ID")
                            .changed()
                }
                Feed::Last => {
                    changed |= text_input(
                        ui,
                        line,
                        "last",
                        &mut self.form.last,
                        "Last N matching copies (optional)",
                    )
                    .changed()
                }
                Feed::History | Feed::Recent => {}
            }
        }
        if changed {
            self.invalidate()
        }
        if button(
            ui,
            action,
            "check-drops",
            if self.busy {
                "Checking…"
            } else {
                "Check drops"
            },
            true,
            !self.busy,
        ) {
            match self.form.request(&self.league) {
                Ok((opt, source)) => self.load_drops(ui.ctx(), opt, source),
                Err(e) => self.notice = Some(Err(e.to_string())),
            }
        }
    }
    fn history_controls(&mut self, ui: &mut Ui, r: Rect) {
        let x = r.left() + 18.;
        let y = r.top() + 38.;
        let edge = r.right() - 18.;
        let a = rect(x, y, (r.width() - 432.).min(280.), 34.);
        field(ui, a, "CHARACTER");
        if text_input(ui, a, "history-owner", &mut self.form.owner, "League only").changed() {
            self.clear_results();
        }
        if button(
            ui,
            rect(a.right() + 12., y, 88., 34.),
            "history-load",
            "Load",
            false,
            !self.busy,
        ) {
            self.preview(ui.ctx());
        }
        let mut ids = self.selected();
        ids.sort_unstable();
        if button(
            ui,
            rect(edge - 278., y, 147., 34.),
            "compare-versions",
            "Compare versions",
            false,
            ids.len() == 2 && !self.busy,
        ) {
            self.compare(ui.ctx(), [ids[0], ids[1]], history::Spending::Show)
        }
        if button(
            ui,
            rect(edge - 118., y, 118., 34.),
            "upgrade-history",
            "Compare",
            true,
            !ids.is_empty() && !self.busy,
        ) {
            self.upgrade_ids = ids;
            self.switch(ui.ctx(), Page::Upgrade);
        }
    }
}
