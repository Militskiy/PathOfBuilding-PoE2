use super::*;

pub(in crate::desktop) struct Export {
    format: Format,
    pub(super) text: String,
}
impl Assistant {
    pub(super) fn craft_export(&mut self, ctx: &Context, format: Format) {
        let Some(report) = self.craft.report.clone() else {
            return;
        };
        self.craft.export = None;
        self.job(ctx, move |_| {
            let text = match format {
                Format::Json => serde_json::to_string_pretty(report.as_ref())?,
                _ => report.markdown(),
            };
            Ok(Reply::CraftExport(Export { format, text }))
        });
    }
    pub(super) fn craft_search(&mut self, ctx: &Context, level: u32) {
        let Some(r) = self.craft.report.as_deref() else {
            return;
        };
        match crate::trade::filters::base(
            &self.league,
            &r.item.base,
            level,
            r.item.quality,
            r.item.sockets.len() as u32,
        ) {
            Ok(search) => self.open_trade(ctx, search.url),
            Err(e) => self.craft.problem = Some(e.to_string()),
        }
    }
}

impl Form {
    pub(super) fn export_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>, busy: bool) {
        section(ui, "Crafting report", |ui| {
            caption(
                ui,
                "Generate a local report from the last checked item. It can include your manual prices, stock, observations and comparison results. Review before sharing.",
            );
            ui.horizontal_wrapped(|ui| {
                for (format, label) in [(Format::Markdown, "Markdown"), (Format::Json, "JSON")] {
                    if ui
                        .add_enabled(
                            !busy && self.report.is_some(),
                            Button::new(label)
                                .selected(self.export.as_ref().is_some_and(|x| x.format == format)),
                        )
                        .clicked()
                    {
                        *action = Some(Action::Export(format));
                    }
                }
                if let Some(doc) = &self.export {
                    if ui.button("Copy full report").clicked() {
                        ui.ctx().copy_text(doc.text.clone());
                    }
                    caption(ui, format!("{} bytes", doc.text.len()));
                }
                if self.report.is_none() && !busy && ui.button("Recheck plan").clicked() {
                    *action = Some(Action::Update);
                }
            });
            if let Some(doc) = &self.export {
                let end = doc.text.floor_char_boundary(20_000);
                if end < doc.text.len() {
                    caption(
                        ui,
                        "Preview limited to 20 kB. Copy full report includes the entire document.",
                    );
                }
                ui.add(
                    Label::new(RichText::new(&doc.text[..end]).monospace())
                        .selectable(true)
                        .wrap(),
                );
            }
        });
    }
}

pub(super) fn search(ui: &mut Ui, action: &mut Option<Action>, r: &p::Report, busy: bool) {
    let level = r.item.item_level;
    let needed = r
        .eligibility
        .iter()
        .filter(|e| !e.target.preferred)
        .filter_map(|e| e.min_level)
        .max()
        .unwrap_or(level);
    if level.max(needed) < 60 || !r.warnings.is_empty() {
        return;
    }
    ui.collapsing("Compare a fresh base on Instant Buyout",|ui|{
        caption(ui,"Search only · Normal bases at the selected level, with at least this quality and socket count. No price ceiling. Verify the implicit, empty sockets, price and availability in game. A new search never replaces this item or advances progress.");
        ui.horizontal_wrapped(|ui|{
            for n in [Some(level),(needed>level).then_some(needed)].into_iter().flatten().filter(|n|(60..=100).contains(n)){
                if ui.add_enabled(!busy,Button::new(format!("Search {} · ilvl {n}",r.item.base))).clicked(){
                    *action=Some(Action::Search(n));
                }
            }
        });
    });
}
