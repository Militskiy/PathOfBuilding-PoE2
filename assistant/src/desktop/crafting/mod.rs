//! The planner is independent of the current character and the trade browser.
//! Load the catalog, parse, search and reprice on the app's cancellable worker.
use super::{theme::*, *};
use crate::{
    craft::{Side, planner as p},
    market::browse::Record,
};
mod impact;
pub(super) use impact::ImpactAnswer;
mod editor;
mod export;
pub(super) use export::Export;
mod guarantees;
mod odds;
mod rehearsal;
mod supplies;
#[cfg(test)]
mod tests;
mod tracker;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Base,
    Targets,
    Review,
    Supplies,
    Track,
    Exalt,
    Rehearsal,
    Report,
}

#[derive(Default)]
pub(super) struct Form {
    pub(super) cancel: p::Cancel,
    tab: Tab,
    raw: String,
    draft: editor::Draft,
    store: supplies::Editor,
    simulation: p::Settings,
    local: impact::Selector,
    pub(super) export: Option<Export>,
    branch: usize,
    exalt_ui: odds::Controls,
    journal: Arc<p::Journal>,
    tracker: tracker::Entry,
    assumption: Option<(String, u32, bool)>,
    item: Option<p::Item>,
    request: p::Request,
    report: Option<Arc<p::Report>>,
    problem: Option<String>,
    list: Vec<editor::Choice>,
}

pub(super) struct Answer {
    changed: Option<Arc<p::Journal>>,
    previous: Option<Arc<p::Report>>,
    parsed: Option<(p::Item, String, p::Request, Vec<editor::Choice>)>,
    report: Result<Arc<p::Report>, String>,
}
enum Start {
    Json(String, p::Goals),
    Copy(String),
    Stored { owner: String, id: i64 },
    Assumed(String, u32),
}
impl Start {
    fn parse(self, home: &std::path::Path, league: &str) -> Result<(p::Item, String, p::Request)> {
        let item = match self {
            Self::Json(raw, goals) => {
                let item = p::read_item(&raw)?;
                let cleaned = if ["sword73", "sword82", "one-exalt", "boots", "normal", "rare"]
                    .iter()
                    .any(|key| raw == p::example(key))
                {
                    raw
                } else {
                    item.editor_json()?
                };
                return Ok((
                    item,
                    cleaned,
                    p::Request {
                        goals,
                        ..Default::default()
                    },
                ));
            }
            Self::Copy(raw) => p::item_from_copy(&raw)?,
            Self::Stored { owner, id } => {
                let d = history::get(&storage::open(home, false)?, league, &owner, id, true)?;
                p::item_from_copy(
                    &d.item
                        .context("This drop has no item copy. Paste one item in Crafting.")?
                        .raw,
                )?
            }
            Self::Assumed(name, ilvl) => p::normal(&name, ilvl)?,
        };
        let raw = item.as_json()?;
        Ok((item, raw, Default::default()))
    }
}
enum Change {
    Undo,
    Record(Box<p::Observation>),
}
enum Action {
    Change(Change),
    Reset,
    Import(Start),
    Update,
    Rehearse,
    LoadBuilds,
    Export(Format),
    Search(u32),
    Compare,
    Clear,
    Cancel,
}

impl Assistant {
    pub(super) fn plan_row(&mut self, ctx: &Context, row: &Row) {
        if !self.craft.journal.is_empty() {
            self.switch(ctx, Page::Crafting);
            self.craft.tab = Tab::Track;
            self.craft.problem =
                Some("End the current crafting session before opening another item.".into());
            return;
        }
        let page = self.page;
        let copy = self.batch.as_deref().and_then(|(run, _)| {
            run.table
                .iter()
                .find(|d| {
                    if row.loot_id.is_some() {
                        d.loot_id == row.loot_id
                    } else {
                        d.fingerprint == row.id
                    }
                })
                .and_then(|d| d.item.as_ref())
                .map(|i| i.raw.clone())
        });
        let owner = if page == Page::Upgrade {
            self.upgrade.name.clone()
        } else {
            self.form.owner.clone()
        };
        self.craft.cancel.cancel();
        self.craft = Form::default();
        self.switch(ctx, Page::Crafting);
        if let Some(Record::Base {
            base, item_level, ..
        }) = row.market.as_deref()
        {
            self.craft.assumption = Some((base.name.clone(), *item_level, false));
        } else if page == Page::Quick
            && let Some(raw) = copy
        {
            self.crafting_run(ctx, Some(Start::Copy(raw)));
        } else if let Some(id) = row.loot_id {
            self.crafting_run(ctx, Some(Start::Stored { owner, id }));
        } else {
            self.craft.problem =
                Some("This row has no complete equipment copy. Paste one item below.".into())
        }
    }
    pub(super) fn crafting_resume(&mut self, ctx: &Context) {
        if self.craft.item.is_some() {
            self.crafting_run(ctx, None)
        }
    }
    fn crafting_run(&mut self, ctx: &Context, start: Option<Start>) {
        self.crafting_task(ctx, start, None)
    }
    fn rehearse(&mut self, ctx: &Context) {
        self.craft.request.rehearsal = Some(self.craft.simulation);
        self.crafting_task(ctx, None, None);
        self.craft.request.rehearsal = None;
    }
    fn crafting_task(&mut self, ctx: &Context, start: Option<Start>, change: Option<Change>) {
        let league = self.league.clone();
        let state = &mut self.craft;
        state.problem = None;
        state.export = None;
        let previous = state.report.take().filter(|_| change.is_some());
        state.tracker.reset_input();
        state.branch = 0;
        if start.is_some() {
            state.store = Default::default();
            state.local = Default::default();
            state.simulation = Default::default();
            state.exalt_ui = Default::default();
            state.journal = Default::default();
            state.tracker = Default::default();
            state.item = None;
            state.tab = Tab::Base;
            state.assumption = None;
        }
        let current = state.item.clone();
        let journal = state.journal.clone();
        let request = state.request.clone();
        let cancel = p::Cancel::default();
        let ticket = cancel.clone();
        self.job(ctx, move |home| {
            let mut answer = Answer {
                parsed: None,
                changed: None,
                previous: previous.clone(),
                report: Err("Cancelled".into()),
            };
            let run = || -> Result<Arc<p::Report>> {
                cancel.check()?;
                if let Some(source) = start {
                    let (item, raw, request) = source.parse(&home, &league)?;
                    let choices = editor::choices(&item);
                    answer.parsed = Some((item.clone(), raw, request.clone(), choices));
                    return Ok(Arc::new(p::analyze(
                        &home, &league, &item, &request, &cancel,
                    )?));
                }
                if let Some(change) = change {
                    let (result, journal) = match change {
                        Change::Record(input) => p::advance(
                            &home,
                            previous
                                .as_deref()
                                .context("Review the item before recording")?,
                            &journal,
                            &input,
                            &cancel,
                        )?,
                        Change::Undo => {
                            let mut stored = (*journal).clone();
                            let mut revised = request;
                            let item = stored.undo(&mut revised)?;
                            (
                                p::analyze_in(&home, &league, &item, &revised, &cancel, &stored)?,
                                stored,
                            )
                        }
                    };
                    answer.changed = Some(Arc::new(journal));
                    return Ok(Arc::new(result));
                }
                Ok(Arc::new(p::analyze_in(
                    &home,
                    &league,
                    &current.context("Read the starting item first")?,
                    &request,
                    &cancel,
                    &journal,
                )?))
            };
            answer.report = run().map_err(|e| e.to_string());
            Ok(Reply::Crafting(Box::new(answer)))
        });
        self.craft.cancel = ticket;
    }
    pub(super) fn crafting_reply(&mut self, answer: Answer) {
        let state = &mut self.craft;
        if let Some((item, raw, request, list)) = answer.parsed {
            state.item = Some(item);
            state.raw = raw;
            state.request = request;
            state.draft = Default::default();
            state.list = list;
            state.tab = if state.raw == p::example("one-exalt") {
                Tab::Exalt
            } else {
                Tab::Targets
            };
        }
        match answer.report {
            Ok(report) => {
                if let Some(journal) = answer.changed {
                    state.journal = journal;
                    state.item = Some(report.item.clone());
                    state.request = report.request.clone();
                    state.raw = report.item.as_json().unwrap_or_default();
                    state.tracker = Default::default();
                    state.tab = Tab::Track;
                }
                state.problem = None;
                state.report = Some(report);
            }
            Err(error) => {
                state.problem = Some(error);
                state.report = answer.previous;
            }
        }
    }
    pub(super) fn crafting_page(&mut self, parent: &mut Ui, area: Rect) {
        let mut ui = parent.new_child(UiBuilder::new().id_salt("crafting-page").max_rect(area));
        ui.set_clip_rect(parent.clip_rect().intersect(area));
        ui.spacing_mut().item_spacing = vec2(9., 9.);
        let mut action = None;
        let busy = self.busy;
        let state = &mut self.craft;
        state.drop_obsolete_results();
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::Base, "Base item"),
                (Tab::Targets, "Targets"),
                (Tab::Review, "Plan"),
                (Tab::Supplies, "Materials"),
                (Tab::Track, "Progress"),
                (Tab::Exalt, "One Exalt"),
                (Tab::Rehearsal, "Rehearse"),
                (Tab::Report, "Report"),
            ] {
                let enabled = tab == Tab::Base || state.item.is_some();
                let active = tab == state.tab;
                let b = Button::new(RichText::new(label).font(strong(14.)).color(if active {
                    GOLD
                } else {
                    TEXT
                }))
                .fill(if active { rgb(56, 44, 31) } else { PANEL })
                .stroke(Stroke::new(1., if active { BRASS } else { LINE }))
                .min_size(vec2(86., 32.));
                let response = ui.add_enabled(enabled, b);
                identify(&response, label);
                if response.clicked() {
                    state.tab = tab;
                }
            }
            if busy {
                ui.spinner();
                if ui.button("Cancel").clicked() {
                    action = Some(Action::Cancel)
                }
            } else if let Some(r) = &state.report {
                let total = r.eligibility.len() + r.conditions.len();
                let done = r.eligibility.iter().filter(|e| e.met).count()
                    + r.conditions.iter().filter(|e| e.met).count();
                let label = if total == 0 {
                    "Choose targets".into()
                } else if total == 1 {
                    format!("{done} / 1 target met")
                } else {
                    format!("{done} / {total} targets met")
                };
                let color = if r.conflicts.is_empty() && r.warnings.is_empty() {
                    TEAL
                } else {
                    AMBER
                };
                ui.add(Label::new(RichText::new(label).color(color)).extend());
            }
        });
        ui.separator();
        ScrollArea::vertical()
            .id_salt(("craft-scroll", state.tab))
            .auto_shrink([false, false])
            .show(&mut ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(issue) = &state.problem {
                    ui.colored_label(BAD, issue);
                }
                match state.tab {
                    Tab::Base if !state.journal.is_empty()=>state.session_summary(ui,&mut action),
                    Tab::Base => state.base_panel(ui, busy, &mut action),
                    Tab::Targets if !state.journal.is_empty()=>{
                        caption(ui,"Targets and keepers are fixed while inputs are recorded. Undo the steps or end this session to start a new plan.");
                        ui.add_enabled_ui(false,|ui|state.target_panel(ui,&mut action));
                    }
                    Tab::Targets => state.target_panel(ui, &mut action),
                    Tab::Track=>state.track_panel(ui,&mut action,busy),
                    Tab::Exalt=>state.exalt_panel(ui,&mut action),
                    Tab::Rehearsal=>state.rehearsal_panel(ui,&mut action,busy),
                    Tab::Review => state.review_panel(ui, &mut action,busy),
                    Tab::Report=>state.export_panel(ui,&mut action,busy),
                    Tab::Supplies => state.supply_panel(ui, &self.league, &mut action),
                }
                ui.add_space(12.);
                reveal_focus(ui);
            });
        match action {
            Some(Action::Change(change)) => self.crafting_task(parent.ctx(), None, Some(change)),
            Some(Action::Reset) => {
                self.invalidate();
                self.craft = Form::default();
            }
            Some(Action::Import(source)) => self.crafting_run(parent.ctx(), Some(source)),
            Some(Action::Update) => self.crafting_run(parent.ctx(), None),
            Some(Action::Rehearse) => self.rehearse(parent.ctx()),
            Some(Action::LoadBuilds) => self.impact_load(parent.ctx()),
            Some(Action::Compare) => self.impact_compare(parent.ctx()),
            Some(Action::Export(format)) => self.craft_export(parent.ctx(), format),
            Some(Action::Search(level)) => self.craft_search(parent.ctx(), level),
            Some(Action::Cancel) => {
                self.invalidate();
                self.craft.problem = Some("Cancelled. No result or expense was recorded.".into());
            }
            Some(Action::Clear) => {
                self.invalidate();
                self.craft.item = None;
                self.craft.report = None;
                self.craft.problem = None;
                self.craft.request = Default::default();
            }
            None => (),
        }
    }
}

impl Form {
    fn drop_obsolete_results(&mut self) {
        let Some(report) = self.report.as_mut() else {
            return;
        };
        if report
            .request
            .rehearsal
            .is_some_and(|s| s != self.simulation)
        {
            let r = Arc::make_mut(report);
            r.rehearsal = None;
            r.rehearsal_issue = None;
            r.request.rehearsal = None;
            self.export = None;
        }
        if report
            .comparison
            .as_ref()
            .is_some_and(|v| v.branch != self.branch || !self.local.same_selection())
        {
            Arc::make_mut(report).comparison = None;
            self.export = None;
        }
    }
}

fn section(ui: &mut Ui, title: &str, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1., LINE))
        .corner_radius(6)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(serif(21.)).color(PAPER));
            draw(ui)
        });
}
fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).font(body(13.)).color(MUTED));
}
fn mark(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).font(strong(12.)).color(GOLD));
}
