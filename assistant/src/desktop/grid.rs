use super::{panels::card, theme::*, *};

pub(super) fn clipped(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) -> bool {
    let mut job = text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = text::TextWrapping::truncate_at_width(r.width().max(1.));
    let g = p.layout_job(job);
    let cut = g.elided;
    p.galley(
        pos2(r.left(), r.center().y - g.size().y * 0.5 - 1.),
        g,
        color,
    );
    cut
}
// Minimum widths leave room for the action at the far right. The numeric
// values, sort keys and order remain those of the full table.
fn widths(columns: &[crate::report::Column], space: f32) -> Vec<f32> {
    let max: f32 = columns.iter().map(|c| c.width).sum();
    let min: f32 = columns.iter().map(|c| c.compact_width).sum();
    if space >= max || max <= min || min <= 0. {
        return columns
            .iter()
            .map(|c| c.width * space / max.max(1.))
            .collect();
    }
    let factor = ((space - min) / (max - min)).clamp(0., 1.);
    let shrink = (space / min).min(1.);
    columns
        .iter()
        .map(|c| (c.compact_width + (c.width - c.compact_width) * factor) * shrink)
        .collect()
}
fn toggle(
    ui: &mut Ui,
    r: Rect,
    selected: bool,
    id: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
) -> bool {
    let response = click(ui, r, id);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, selected, name));
    let box_r = Rect::from_center_size(r.center(), vec2(14., 14.));
    let p = ui.painter();
    p.rect_filled(box_r, 3, INK);
    stroke(
        p,
        box_r,
        3,
        if selected {
            GOLD
        } else if response.has_focus() || response.hovered() {
            TEAL
        } else {
            rgb(87, 98, 97)
        },
    );
    if selected {
        let c = box_r.center();
        p.add(Shape::line(
            vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(4., -4.)],
            Stroke::new(1.6, GOLD),
        ));
    }
    if response.has_focus() {
        stroke(p, box_r.expand(3.), 4, TEAL);
    }
    response.on_hover_text(name).clicked()
}

impl Assistant {
    pub(super) fn results(&mut self, ui: &mut Ui, r: Rect) {
        card(ui, r);
        let p = ui.painter().clone();
        let x = r.left() + 17.;
        let y = r.top();
        let edge = r.right() - 15.;
        let fmt = rect(edge - 105., y + 13., 105., 33.);
        let filter = rect(fmt.left() - 193., fmt.top(), 181., 33.);
        let ids = self.selected();
        let compare = self.page == Page::Quick && !ids.is_empty();
        let right_edge = if compare {
            filter.left() - 116.
        } else {
            filter.left() - 12.
        };
        let title = if self.table.title.is_empty() {
            self.page.title()
        } else {
            &self.table.title
        };
        clipped(
            &p,
            rect(x, y + 11., right_edge - x, 34.),
            title,
            serif(20.),
            PAPER,
        );
        if compare
            && button(
                ui,
                rect(filter.left() - 109., fmt.top(), 99., 33.),
                "upgrade-quick",
                "Compare",
                true,
                !self.busy,
            )
        {
            self.upgrade_ids = ids;
            self.switch(ui.ctx(), Page::Upgrade);
            return;
        }
        let mut format = self.format;
        if panels::choice(
            ui,
            fmt,
            "format",
            &mut format,
            &[
                (Format::Table, "Table".into()),
                (Format::Markdown, "Markdown".into()),
                (Format::Json, "JSON".into()),
            ],
            "",
        ) {
            self.set_format(format)
        }
        let summary = if self.busy {
            "Working locally…"
        } else {
            &self.table.summary
        };
        let summary_rect = rect(x, y + 48., edge - x, 26.);
        let clipped_summary = clipped(
            &p,
            summary_rect,
            summary,
            body(13.5),
            if self.page == Page::Cache && self.market.stamp.stale {
                AMBER
            } else {
                MUTED
            },
        );
        if !self.busy && !summary.is_empty() {
            let more = click(ui, summary_rect, "report-info");
            more.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("Report details. {summary}"))
            });
            if more.has_focus() {
                stroke(&p, summary_rect, 3, TEAL);
            }
            let tooltip = if clipped_summary {
                format!("{summary}\nShow summary and notes")
            } else {
                "Show summary and notes".into()
            };
            if more.on_hover_text(tooltip).clicked() {
                self.report_open = true;
            }
        }
        if self.format != Format::Table {
            if button(
                ui,
                filter,
                "copy-formatted",
                "Copy report",
                false,
                !self.rendered.is_empty(),
            ) {
                ui.ctx().copy_text(self.rendered.clone());
            }
            let area = rect(x, y + 82., edge - x, (r.height() - 99.).max(40.));
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt("formatted")
                    .max_rect(area)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            ScrollArea::both().show(&mut child, |ui| {
                ui.add(
                    Label::new(RichText::new(&self.rendered).monospace().size(13.))
                        .selectable(true)
                        .extend(),
                );
            });
            return;
        }
        if !self.page.market_search() {
            let mut q = self.selection.query.clone();
            let response = panels::text_input(ui, filter, "filter", &mut q, "Filter results");
            if response.changed() {
                self.order = None;
                self.selection.filter(q)
            }
            if !self.dialog_open() && ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                response.request_focus();
            }
        }
        let can_page = !self.dialog_open() && !Popup::is_any_open(ui.ctx());
        let order = self
            .order
            .get_or_insert_with(|| self.selection.order(&self.table));
        let total = order.len();
        if self.page.market_search() {
            let rank = if total == 1 {
                self.table.rows[order[0]].rank
            } else {
                None
            };
            let text = if let Some(rank) = rank {
                format!(
                    "Price rank #{rank} of {}",
                    self.table.rows.iter().filter(|r| r.rank.is_some()).count()
                )
            } else {
                format!("{total} matches in the index")
            };
            right(
                &p,
                pos2(filter.right(), filter.center().y),
                text,
                body(13.),
                TEAL,
            );
        }
        let bottom = r.bottom() - 42.;
        let has_notes =
            !self.table.notes.is_empty() || self.table.rows.iter().any(|r| !r.warnings.is_empty());
        let header_y = y + 82.;
        let row_height = if r.height() < 395. { 34. } else { 41. };
        let notes_h = if has_notes && r.height() > 285. {
            60.
        } else {
            0.
        };
        let size =
            (((bottom - header_y - 34. - notes_h - 4.) / row_height).floor() as usize).max(1);
        if can_page {
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::PageDown)) {
                self.selection.page = self.selection.page.saturating_add(1);
            }
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::PageUp)) {
                self.selection.page = self.selection.page.saturating_sub(1);
            }
        }
        let show = self.selection.visible(order, size).to_vec();
        let pages = total.div_ceil(size).max(1);
        let area = rect(
            r.left() + 1.,
            header_y,
            r.width() - 2.,
            (bottom - header_y - notes_h).max(40.),
        );
        if order.is_empty() {
            line(&p, area.left_top(), area.right_top(), LINE);
            let empty = if self.busy {
                "Loading…"
            } else if !self.selection.query.is_empty() {
                "No matching rows"
            } else if self.page == Page::Quick {
                "No saved drops to show"
            } else {
                "No results yet"
            };
            center(&p, area.center(), empty, body(15.), MUTED);
        } else {
            self.grid(ui, area, &show, row_height);
        }
        if notes_h > 0. {
            let note = self
                .table
                .notes
                .first()
                .cloned()
                .or_else(|| {
                    self.table.rows.iter().find_map(|r| {
                        r.warnings
                            .first()
                            .map(|note| format!("{} · {note}", r.cells[0].text))
                    })
                })
                .unwrap_or_default();
            label(&p, pos2(x, bottom - 41.), "NOTES", strong(11.), GOLD);
            let note_r = rect(x, bottom - 32., edge - x, 26.);
            clipped(&p, note_r, &note, body(13.5), MUTED);
            let notes = self.table.notes.join("\n");
            let more = if notes.is_empty() { note } else { notes };
            ui.interact(note_r, ui.scope_id().with("notes"), Sense::hover())
                .on_hover_text(more);
        }
        line(
            &p,
            pos2(r.left() + 1., bottom),
            pos2(r.right() - 1., bottom),
            LINE,
        );
        let status = if r.width() < 753. && pages > 1 {
            if self.page.is_market() || self.selection.ids.is_empty() {
                format!(
                    "{total} of {} rows   ·   {} ms",
                    self.table.rows.len(),
                    self.elapsed.as_millis()
                )
            } else {
                format!("{total} rows   ·   {} selected", self.selection.ids.len())
            }
        } else if self.page.is_market() {
            format!(
                "{} of {} rows   ·   {} ms",
                total,
                self.table.rows.len(),
                self.elapsed.as_millis()
            )
        } else {
            format!(
                "{} of {} rows   ·   {} selected   ·   {} ms",
                total,
                self.table.rows.len(),
                self.selection.ids.len(),
                self.elapsed.as_millis()
            )
        };
        let footer_w = if pages > 1 {
            r.center().x - x - 102.
        } else {
            edge - x - 140.
        };
        let footer = rect(x, bottom + 7., footer_w, 28.);
        if clipped(&p, footer, &status, body(12.5), MUTED) {
            ui.interact(footer, ui.scope_id().with("rows"), Sense::hover())
                .on_hover_text(status);
        }
        if pages > 1 {
            let mid = r.center().x;
            if button(
                ui,
                rect(mid - 95., bottom + 6., 42., 30.),
                "previous",
                "‹",
                false,
                self.selection.page > 0,
            ) {
                self.selection.page -= 1;
            }
            center(
                &p,
                pos2(mid, bottom + 21.),
                format!("{} / {}", self.selection.page + 1, pages),
                body(13.),
                TEXT,
            );
            if button(
                ui,
                rect(mid + 53., bottom + 6., 42., 30.),
                "next",
                "›",
                false,
                self.selection.page + 1 < pages,
            ) {
                self.selection.page += 1;
            }
        }
        diamond(&p, pos2(edge - 116., bottom + 21.), 3., TEAL, TEAL);
        right(
            &p,
            pos2(edge, bottom + 21.),
            "Instant Buyout only",
            strong(12.),
            TEAL,
        );
    }
    fn grid(&mut self, ui: &mut Ui, area: Rect, show: &[usize], line_h: f32) {
        let check = matches!(self.page, Page::Quick | Page::History);
        let asks = area.width() >= 800.
            && self.table.can_save
            && self.table.rows.iter().any(|r| r.search.is_some());
        let left_pad = if check { 43. } else { 16. };
        let quotes = self.page == Page::Exchange;
        let end = if asks || quotes { 76. } else { 12. };
        let w = area.width();
        let sizes = widths(&self.table.columns, w - left_pad - end);
        let compact = area.width() < 745.;
        let gap = if compact { 5. } else { 7. };
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("grid", self.page))
                .max_rect(area)
                .layout(Layout::top_down(Align::LEFT)),
        );
        let mut open = None;
        ScrollArea::both()
            .id_salt(self.page)
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let (r, _) = ui
                    .allocate_exact_size(vec2(w, 34. + line_h * show.len() as f32), Sense::hover());
                let p = ui.painter().clone();
                let header = rect(r.left(), r.top(), w, 34.);
                p.rect_filled(header, 0, rgb(30, 34, 36));
                line(&p, header.left_top(), header.right_top(), LINE);
                let mut x = r.left() + left_pad;
                if check {
                    let ids: Vec<_> = show
                        .iter()
                        .map(|&i| &self.table.rows[i])
                        .filter(|r| r.loot_id.is_some())
                        .map(|r| r.id.clone())
                        .collect();
                    let all =
                        !ids.is_empty() && ids.iter().all(|id| self.selection.ids.contains(id));
                    if !ids.is_empty()
                        && toggle(
                            ui,
                            rect(r.left() + 6., r.top() + 3., 28., 28.),
                            all,
                            "all",
                            "Select saved items on this page",
                        )
                    {
                        for id in ids {
                            if all {
                                self.selection.ids.remove(&id);
                            } else {
                                self.selection.ids.insert(id);
                            }
                        }
                    }
                }
                for (i, column) in self.table.columns.iter().enumerate() {
                    let cell = rect(x, header.top(), sizes[i] - gap, 34.);
                    let response = click(ui, cell, ("sort", i));
                    response.widget_info(|| {
                        WidgetInfo::labeled(Role::Button, true, format!("Sort by {}", column.title))
                    });
                    let mark = match self.selection.sort.or(self.table.default_sort) {
                        Some((n, true)) if n == i => " ↓",
                        Some((n, false)) if n == i => " ↑",
                        _ => "",
                    };
                    clipped(
                        &p,
                        cell,
                        &format!("{}{mark}", column.heading(cell.width())),
                        strong(11.),
                        if response.has_focus() || response.hovered() || !mark.is_empty() {
                            GOLD
                        } else {
                            MUTED
                        },
                    );
                    if response.has_focus() {
                        stroke(&p, cell.shrink(1.), 3, TEAL);
                    }
                    if response
                        .on_hover_text(format!("Sort all rows by {}", column.title))
                        .clicked()
                    {
                        self.order = None;
                        self.selection.sort_by(i, column.numeric);
                    }
                    x += sizes[i];
                }
                if asks || quotes {
                    label(
                        &p,
                        pos2(header.right() - 68., header.center().y),
                        if quotes { "QUOTES" } else { "ASKS" },
                        strong(11.),
                        MUTED,
                    )
                }
                for (n, &i) in show.iter().enumerate() {
                    let row = &self.table.rows[i];
                    let y = header.bottom() + n as f32 * line_h;
                    let zone = rect(r.left(), y, w, line_h);
                    let marked = self.selection.ids.contains(&row.id);
                    if n % 2 == 1 || marked {
                        p.rect_filled(
                            zone,
                            0,
                            if marked {
                                rgb(46, 42, 33)
                            } else {
                                rgb(25, 29, 31)
                            },
                        );
                    }
                    if check
                        && row.loot_id.is_some()
                        && toggle(
                            ui,
                            rect(r.left() + 6., zone.center().y - 14., 28., 28.),
                            marked,
                            ("pick", &row.id),
                            &format!("Select {}", row.cells[0].text),
                        )
                    {
                        if marked {
                            self.selection.ids.remove(&row.id);
                        } else {
                            self.selection.ids.insert(row.id.clone());
                        }
                    }
                    let mut x = r.left() + left_pad;
                    for (j, (c, column)) in row.cells.iter().zip(&self.table.columns).enumerate() {
                        let cell = rect(x, y, sizes[j] - gap, line_h);
                        let interactive = j == 0 || c.url.is_some();
                        let response = if interactive {
                            click(ui, cell, ("cell", &row.id, j))
                        } else {
                            ui.interact(
                                cell,
                                ui.scope_id().with(("cell", &row.id, j)),
                                Sense::hover(),
                            )
                        };
                        let focus = response.has_focus() || interactive && response.hovered();
                        let font = if c.badge {
                            strong(if compact { 11.5 } else { 12.5 })
                        } else if j == 0 || c.url.is_some() {
                            strong(if compact { 12.5 } else { 13.5 })
                        } else {
                            body(if compact { 12.5 } else { 13.5 })
                        };
                        let color = if focus
                            || self.page.is_market()
                                && self.table.default_sort.is_some_and(|(index, _)| index == j)
                                && c.value.is_some()
                        {
                            GOLD
                        } else if c.badge {
                            pill_color(&c.text)
                        } else if c.url.is_some() {
                            TEAL
                        } else if matches!(c.text.as_str(), "unknown" | "–") {
                            MUTED
                        } else {
                            TEXT
                        };
                        let text = if j == 0
                            && self.page == Page::Uniques
                            && self.order.as_ref().is_some_and(|v| v.len() > 1)
                            && let Some(rank) = row.rank
                        {
                            format!("#{rank}  {}", c.text)
                        } else if column.timestamp
                            && cell.width() < 115.
                            && let Some(date) = c
                                .value
                                .and_then(|ts| chrono::DateTime::from_timestamp(ts as i64, 0))
                        {
                            date.format(if cell.width() < 82. {
                                "%d %b"
                            } else {
                                "%d %b %H:%M"
                            })
                            .to_string()
                        } else if c.url.is_some() && cell.width() >= 62. {
                            format!("{} ↗", c.text)
                        } else {
                            c.text.clone()
                        };
                        let mut draw = cell;
                        if c.badge {
                            let width =
                                (p.layout_no_wrap(text.clone(), font.clone(), color).size().x
                                    + 17.)
                                    .min(cell.width());
                            let badge = rect(x, cell.center().y - 11.5, width, 23.);
                            p.rect_filled(badge, 3, color.gamma_multiply(0.115));
                            stroke(&p, badge, 3, color.gamma_multiply(0.35));
                            draw = badge.shrink2(vec2(7., 0.));
                        }
                        let cut = clipped(&p, draw, &text, font, color);
                        if response.has_focus() {
                            stroke(&p, cell.shrink(2.), 3, TEAL)
                        }
                        if interactive {
                            response.widget_info(|| {
                                WidgetInfo::labeled(
                                    Role::Button,
                                    true,
                                    if c.url.is_some() {
                                        format!(
                                            "Open Instant Buyout for {} · {}",
                                            row.cells[0].text, c.text
                                        )
                                    } else {
                                        format!(
                                            "Details for {}. {}",
                                            row.cells[0].text,
                                            row.cells
                                                .iter()
                                                .zip(&self.table.columns)
                                                .skip(1)
                                                .map(|(value, key)| format!(
                                                    "{} {}",
                                                    key.title, value.text
                                                ))
                                                .collect::<Vec<_>>()
                                                .join(". ")
                                        )
                                    },
                                )
                            });
                            if response.clicked() {
                                if let Some(link) = &c.url {
                                    open = Some(link.clone());
                                } else {
                                    self.row = Some(row.clone());
                                }
                            }
                        }
                        if cut || !c.hint.is_empty() || interactive || text != c.text {
                            response.on_hover_text(format!("{}\n{}", c.text, c.hint).trim());
                        }
                        x += sizes[j];
                    }
                    if quotes && row.id != "ex" {
                        let quote = market::Quote::from(row);
                        let text = if quote.as_ref().is_some_and(|q| q.exists) {
                            "Edit"
                        } else {
                            "Add"
                        };
                        if button(
                            ui,
                            rect(zone.right() - 71., zone.center().y - 14., 58., 28.),
                            &format!("quote-{}", row.id),
                            text,
                            false,
                            !self.busy,
                        ) {
                            self.market.quote = quote;
                        }
                    }
                    if asks
                        && row.search.is_some()
                        && button(
                            ui,
                            rect(zone.right() - 71., zone.center().y - 14., 58., 28.),
                            &format!("save-{}", row.id),
                            "Save",
                            false,
                            !self.busy,
                        )
                    {
                        self.row = Some(row.clone());
                        self.sample = Some(SampleForm::default());
                    }
                }
            });
        if let Some(url) = open {
            self.open_trade(ui.ctx(), url)
        }
    }
}
