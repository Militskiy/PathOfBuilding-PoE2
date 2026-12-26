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
    let response = ComboBox::from_id_salt(id)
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
    identify(&response, &format!("{} · {text}", field_name(id, empty)));
    *selected != old
}
fn field_name<'a>(id: &'a str, fallback: &'a str) -> &'a str {
    match id {
        "league" => "League",
        "feed" => "Drop source",
        "save" => "Loot history",
        "prices" => "Instant Buyout pricing",
        "format" => "Results format",
        "character" => "Character",
        "skill" => "PoB2 skill",
        "compare-source" => "Saved items",
        "recent" | "last" | "last-gear" => "Number of items",
        "file" => "Item file",
        "batch" => "Pending batch ID",
        "new-league" => "League name",
        "history-owner" => "History character",
        "filter" => "Filter results",
        "market-search" => "Search the index",
        "level" => "Item level",
        "QUALITY" => "Quality",
        "SOCKETS" => "Sockets",
        _ if !fallback.is_empty() => fallback,
        _ => id,
    }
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
    let response = ui.put(
        r,
        TextEdit::singleline(value)
            .id_salt(id)
            .margin(vec2(9., 6.))
            .hint_text(hint)
            .desired_width(r.width()),
    );
    identify(&response, field_name(id, hint));
    response
}
pub(super) fn card(ui: &mut Ui, r: Rect) {
    ui.painter().rect_filled(r, 5, PANEL);
    stroke(ui.painter(), r, 5, LINE);
}
impl Assistant {
    pub(super) fn panels(&mut self, ui: &mut Ui) {
        let view = ui.max_rect();
        let canvas = view.size().max(vec2(724., 480.));
        if canvas != view.size() {
            ScrollArea::both()
                .id_salt("scaled-workspace")
                .show(ui, |ui| {
                    let (area, _) = ui.allocate_exact_size(canvas, Sense::hover());
                    let mut child =
                        ui.new_child(UiBuilder::new().id_salt("workspace").max_rect(area));
                    self.workspace(&mut child, area);
                    reveal_focus(ui);
                });
        } else {
            self.workspace(ui, view);
        }
    }
    fn workspace(&mut self, ui: &mut Ui, s: Rect) {
        let compact = s.width() < 880. || s.height() < 636.;
        let sidebar = if compact {
            80.
        } else if s.width() < 1010. {
            186.
        } else if s.width() < 1140. {
            205.
        } else {
            234.
        };
        let height = if s.height() < 590. {
            88.
        } else if s.height() < 740. {
            124.
        } else {
            161.
        };
        let pad = if compact {
            10.
        } else if s.width() < 1140. {
            16.
        } else {
            26.
        };
        let gap = if s.height() < 590. { 9. } else { 16. };
        ui.painter().rect_filled(s, 0, BG);
        let rail = rect(s.left(), s.top(), sidebar, s.height());
        let banner = rect(rail.right(), s.top(), s.width() - sidebar, height);
        if compact {
            self.compact_rail(ui, rail)
        } else {
            self.rail(ui, rail)
        }
        self.header(ui, banner, pad);
        let x = banner.left() + pad;
        let width = (banner.width() - pad * 2.).max(200.);
        let mut y = banner.bottom() + gap;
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
        if self.page == Page::Account {
            self.account_page(ui, rect(x, y, width, (s.bottom() - y - pad).max(100.)));
            return;
        }
        if self.league.is_empty() {
            self.no_league(ui, rect(x, y, width, (s.bottom() - y - pad).max(100.)));
            return;
        }
        if self.page == Page::Crafting {
            self.crafting_page(ui, rect(x, y, width, (s.bottom() - y - pad).max(100.)));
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
            _ => self.market_controls(ui, r),
        }
        y += size + gap;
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
            "O P T I M I Z E R",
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
        for (i, key) in Page::NAV.into_iter().enumerate() {
            let page = Page::ALL[key];
            if i == 0 || page == Page::Uniques {
                if page == Page::Uniques {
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
                ((r.height() - 354.) / Page::ALL.len() as f32 - 4.).clamp(27., 42.),
            );
            let response = click(ui, area, ("navigation", page));
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, page.title()));
            let response = response.on_hover_text(format!("{}  ·  Alt+{}", page.title(), key + 1));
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
        let title_y = r.bottom()
            - if r.height() < 100. {
                23.
            } else if r.height() > 140. {
                69.
            } else {
                56.
            };
        label(
            &p,
            pos2(x, title_y),
            self.page.title(),
            serif(if r.height() < 100. {
                26.
            } else if r.height() > 140. {
                37.
            } else {
                31.
            }),
            PAPER,
        );
        if r.height() >= 100. {
            label(
                &p,
                pos2(x, r.bottom() - if r.height() > 140. { 27. } else { 20. }),
                self.page.subtitle(),
                body(15.),
                rgb(197, 199, 190),
            );
        }
        // A fresh Account page has no league yet. Keep that state distinct
        // from the action that opens the custom league dialog.
        let mut selected = Some(self.league.clone());
        let mut choices: Vec<_> = self
            .leagues
            .iter()
            .map(|n| (Some(n.clone()), n.clone()))
            .collect();
        for n in ["Standard", "Hardcore"] {
            if !self.leagues.iter().any(|k| k == n) {
                choices.push((Some(n.into()), n.into()))
            }
        }
        choices.push((None, "Choose another league…".into()));
        let area = rect(x + 58., y, 238f32.min(r.width() - pad * 2. - 270.), 34.);
        if choice(
            ui,
            area,
            "league",
            &mut selected,
            &choices,
            "Choose a league",
        ) {
            if let Some(selected) = selected {
                self.set_league(ui.ctx(), selected)
            } else {
                self.choose = true
            }
        }
        if button(
            ui,
            rect(r.right() - pad - 198., y, 198., 34.),
            "engine",
            "Check for updates",
            false,
            true,
        ) {
            self.open_updates(ui.ctx())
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
                (Prices::Daily, "Saved + daily refresh".into()),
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
            if !self.form.owner.is_empty() && self.form.owner != self.upgrade.name {
                self.upgrade.name.clone_from(&self.form.owner);
                self.upgrade.pick();
            }
            self.switch(ui.ctx(), Page::Upgrade);
        }
    }
}

impl Assistant {
    // Keep every page and the refresh action available on scaled laptop displays.
    fn compact_rail(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, RAIL);
        line(&p, r.right_top(), r.right_bottom(), rgb(69, 57, 42));
        let x = r.center().x;
        crest(&p, pos2(x, r.top() + 23.), 0.82);
        let step = ((r.height() - 144.) / Page::ALL.len() as f32).min(60.);
        let labels = [
            "Quick", "Upgrade", "History", "Crafting", "Account", "Uniques", "Bases", "Exchange",
            "Cache",
        ];
        for (i, key) in Page::NAV.into_iter().enumerate() {
            let page = Page::ALL[key];
            let area = rect(
                r.left() + 4.,
                r.top() + 46. + step * i as f32,
                r.width() - 8.,
                step - 3.,
            );
            let response = click(ui, area, ("navigation", page));
            let selected = self.page == page;
            response
                .widget_info(|| WidgetInfo::selected(Role::Button, true, selected, page.title()));
            let fg = if selected { GOLD } else { TEXT };
            if selected || response.hovered() {
                p.rect_filled(
                    area,
                    4,
                    if selected {
                        rgb(48, 41, 31)
                    } else {
                        rgb(30, 34, 37)
                    },
                );
            }
            if response.has_focus() {
                stroke(&p, area, 4, TEAL)
            }
            icon(
                &p,
                page,
                area.center() - vec2(0., 7.),
                if selected { GOLD } else { MUTED },
            );
            center(
                &p,
                area.center() + vec2(0., 10.),
                labels[i],
                strong(11.5),
                fg,
            );
            if response
                .on_hover_text(format!("{}  ·  Alt+{}", page.title(), key + 1))
                .clicked()
            {
                self.switch(ui.ctx(), page)
            }
        }
        self.cache_summary(ui, rect(r.left(), r.bottom() - 94., r.width(), 94.));
    }
}
