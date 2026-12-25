use super::{
    panels::{choice, field, text_input},
    theme::*,
    *,
};
use crate::{
    catalog,
    market::{
        browse::{self, BaseFilter, Record},
        cache::{self, Stamp, Status},
        exchange,
    },
    price,
};
use std::collections::BTreeMap;

enum Action {
    Inspect,
    Refresh(bool),
}
pub(super) struct Message {
    pub league: String,
    pub generation: u64,
    pub refreshed: bool,
    pub result: Result<Stamp, String>,
}
#[derive(Default)]
pub(super) struct Market {
    pub stamp: Stamp,
    pub status: Option<Status>,
    pub quote: Option<Quote>,
    pub filter: BaseFilter,
    pub generation: u64,
    pub preview_at: Option<i64>,
    pub(super) pending: BTreeMap<String, u64>,
    pub saved: Option<Arc<(loot::Run, Options)>>,
    pub daily: bool,
    pub reload: bool,
    pub catalog_missing: bool,
    pub import_open: bool,
    path: String,
}
enum Task {
    Load,
    Quote(Quote, bool),
    Catalog,
    Import(String),
}
pub(super) struct Loaded {
    pub table: Table,
    pub status: Option<Status>,
    pub stamp: Stamp,
    pub catalog_missing: bool,
    pub message: Option<String>,
}
#[derive(Clone, Debug)]
pub(super) struct Quote {
    pub code: String,
    pub name: String,
    pub buy: String,
    pub sell: String,
    pub exists: bool,
}
impl Quote {
    pub fn from(row: &Row) -> Option<Self> {
        let Record::Exchange { entry } = row.market.as_deref()? else {
            return None;
        };
        if entry.code == "ex" {
            return None;
        }
        Some(Self {
            code: entry.code.clone(),
            name: entry.name.clone(),
            buy: entry.buy.map(|v| v.to_string()).unwrap_or_default(),
            sell: entry.sell.map(|v| v.to_string()).unwrap_or_default(),
            exists: entry.quoted_at.is_some(),
        })
    }
}
impl Market {
    pub fn repriceable(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|b| b.0.table.iter().all(|d| d.loot_id.is_some()))
    }
    pub fn busy(&self, league: &str) -> bool {
        self.pending.contains_key(league)
    }
    pub fn clear(&mut self) {
        self.status = None;
        self.stamp = Stamp {
            stale: true,
            ..Default::default()
        };
        self.saved = None;
        self.quote = None;
        self.daily = false;
        self.reload = false;
        self.import_open = false;
        self.path.clear();
    }
    pub fn accept(&mut self, loaded: Loaded) -> (Table, Option<String>) {
        let Loaded {
            table,
            status,
            stamp,
            catalog_missing,
            message,
        } = loaded;
        self.status = status;
        self.stamp = stamp;
        self.catalog_missing = catalog_missing;
        self.quote = None;
        self.import_open = false;
        (table, message)
    }
}
impl Assistant {
    /// This channel is independent of page navigation. A market update must
    /// never supersede a clipboard read, import or comparison.
    fn market_job(&mut self, ctx: &Context, action: Action) {
        let league = self.league.clone();
        if league.is_empty() || self.market.busy(&league) {
            return;
        }
        self.market.generation = self.market.generation.wrapping_add(1);
        let generation = self.market.generation;
        let home = self.home.clone();
        let ctx = ctx.clone();
        let sender = self.market_sender.clone();
        if matches!(action, Action::Refresh(_)) {
            self.market.pending.insert(league.clone(), generation);
        }
        let start = std::thread::Builder::new()
            .name("market-cache".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| -> Result<(Stamp, bool)> {
                    let at = storage::now();
                    match action {
                        Action::Inspect => Ok((
                            cache::stamp(&storage::open(&home, false)?, &league, at)?,
                            false,
                        )),
                        Action::Refresh(conditional) => {
                            let status = cache::refresh(&home, &league, conditional, at)?;
                            Ok((status.stamp, status.refreshed))
                        }
                    }
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Check the market cache and retry.")));
                let refreshed = result.as_ref().is_ok_and(|(_, v)| *v);
                let result = result.map(|(stamp, _)| stamp).map_err(|e| e.to_string());
                let _ = sender.send(Message {
                    league,
                    generation,
                    result,
                    refreshed,
                });
                ctx.request_repaint();
            });
        if start.is_err() {
            self.market.pending.remove(&self.league);
            self.notice = Some(Err("Unable to start market worker".into()));
        }
    }
    pub(super) fn inspect_market(&mut self, ctx: &Context) {
        self.market_job(ctx, Action::Inspect)
    }
    pub(super) fn refresh_market(&mut self, ctx: &Context) {
        self.market_job(ctx, Action::Refresh(false))
    }
    pub(super) fn poll_market(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.market.daily) {
            self.market_job(ctx, Action::Refresh(true))
        }
        while let Ok(message) = self.market_receiver.try_recv() {
            let refresh_finished =
                self.market.pending.get(&message.league) == Some(&message.generation);
            if refresh_finished {
                self.market.pending.remove(&message.league);
            }
            if message.league != self.league
                || !refresh_finished && message.generation != self.market.generation
            {
                continue;
            }
            match message.result {
                Ok(stamp) => {
                    if refresh_finished {
                        self.market.reload = self.page == Page::Cache
                            || message.refreshed
                                && (matches!(
                                    self.page,
                                    Page::Bases | Page::Exchange | Page::Uniques
                                ) || self.page == Page::Quick && self.market.repriceable());
                        if self.page == Page::Cache
                            && !message.refreshed
                            && stamp.last_error.is_none()
                        {
                            self.notice = Some(Ok("Current feeds are already cached.".into()));
                        }
                    }
                    self.market.stamp = stamp;
                }
                Err(message) => self.notice = Some(Err(message)),
            }
        }
        if self.market.reload
            && !self.busy
            && self.row.is_none()
            && self.market.quote.is_none()
            && !self.market.import_open
        {
            self.market.reload = false;
            if self.page == Page::Quick {
                self.reprice(ctx)
            } else if self.page.is_market() {
                self.load_market(ctx)
            }
        }
        if self.market.busy(&self.league) {
            ctx.request_repaint_after(Duration::from_millis(250))
        }
    }
    pub(super) fn load_market(&mut self, ctx: &Context) {
        self.market_task(ctx, Task::Load)
    }

    fn market_task(&mut self, ctx: &Context, task: Task) {
        let league = self.league.clone();
        let page = self.page;
        let filter = self.market.filter;
        let time = self.market.preview_at;
        self.job(ctx, move |home| {
            let at = time.unwrap_or_else(storage::now);
            let updating = matches!(task, Task::Quote(..) | Task::Import(_));
            let mut db = storage::open(&home, updating)?;
            let mut message = None;
            if matches!(task, Task::Catalog) {
                let info = catalog::download(&home)?;
                message = Some(format!(
                    "Catalog installed · {} craftable bases",
                    info["craftable"]
                ));
            }
            let cat = match catalog::open(&home) {
                Ok(index) => index,
                Err(error) => {
                    message = Some(error.to_string());
                    None
                }
            };
            if let Task::Quote(ref form, auto) = task {
                let names = exchange::names(cat.as_ref())?;
                let prices = (!auto).then_some((form.buy.as_str(), form.sell.as_str()));
                exchange::quote(&mut db, &league, &form.code, &names, prices, at)?;
                message = Some(
                    if auto {
                        "Automatic rate restored."
                    } else {
                        "Midpoint saved for 24 hours. Balances unchanged."
                    }
                    .into(),
                );
            }
            if let Task::Import(path) = task {
                let data =
                    crate::market::read(std::path::Path::new(path.trim().trim_matches('"')))?;
                if data.get("hour").is_some() || data.get("categories").is_some() {
                    cache::import(&mut db, cat.as_ref(), &league, &data, at)?;
                } else if data.get("core").is_some() && data.get("items").is_some() {
                    cache::import_overview(&mut db, &league, &data, at)?;
                } else {
                    crate::market::unique::import(&mut db, &league, &data, at)?;
                }
                message = Some("Local snapshot imported. Observation dates preserved.".into());
            }
            let tx = db.transaction()?;
            let catalog_missing = cat.is_none();
            let stamp = cache::stamp(&tx, &league, at)?;
            let mut status = None;
            let table = match page {
                Page::Uniques => browse::uniques(&tx, &league, cat.as_ref(), at)?,
                Page::Bases => browse::bases(&tx, &league, cat.as_ref(), filter, at)?,
                Page::Exchange => browse::currencies(&tx, &league, cat.as_ref(), at)?,
                Page::Cache => {
                    let coverage = cache::status(&tx, &league, cat.as_ref(), at)?;
                    let table = browse::coverage(&coverage);
                    status = Some(coverage);
                    table
                }
                _ => anyhow::bail!("Choose a market page"),
            };
            Ok(Reply::Market(Box::new(Loaded {
                table,
                status,
                stamp,
                catalog_missing,
                message,
            })))
        })
    }
    pub(super) fn cache_summary(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter();
        let stamp = &self.market.stamp;
        let busy = self.market.busy(&self.league);
        let now = self.market.preview_at.unwrap_or_else(storage::now);
        let age = stamp.observed.map(|t| now.saturating_sub(t));
        let stale = age.is_none_or(|t| !(0..=86400).contains(&t));
        let failed = stamp.last_error.is_some();
        let color = if stale || stamp.partial || failed {
            AMBER
        } else {
            TEAL
        };
        let when = stamp
            .refreshed_local
            .as_deref()
            .unwrap_or("Never refreshed");
        let word = match age {
            _ if busy => "Refreshing…",
            None if failed => "Refresh failed",
            None => "Local prices only",
            Some(_) if stale => "Stale",
            Some(_) if stamp.partial || failed => "Partial",
            _ => "Current",
        };
        let status = match age {
            Some(seconds) if !busy => {
                let elapsed = if (3600..3_600_000).contains(&seconds) {
                    format!("{}h", seconds / 3600)
                } else {
                    storage::age(seconds)
                };
                format!("{word} · {elapsed}")
            }
            _ => word.to_owned(),
        };
        let compact = r.width() < 100.;
        let y = r.top();
        let start = r.left() + 13.;
        let (summary, refresh, action) = if compact {
            let x = r.center().x;
            let short = match age {
                _ if busy => "Loading",
                None if failed => "Failed",
                None => "Local",
                _ => status.as_str(),
            };
            center(p, pos2(x, y + 8.), short, strong(11.5), color);
            if let Some((date, time)) = stamp
                .refreshed_local
                .as_deref()
                .and_then(|v| v.split_once(' '))
            {
                center(p, pos2(x, y + 24.), date, body(11.5), TEXT);
                center(p, pos2(x, y + 39.), time, body(11.5), MUTED);
            } else {
                center(
                    p,
                    pos2(x, y + 29.),
                    if failed { "No cache" } else { "Offline" },
                    body(12.),
                    MUTED,
                );
            }
            (
                rect(r.left() + 3., y, r.width() - 6., 48.),
                rect(r.left() + 5., r.bottom() - 43., r.width() - 10., 34.),
                "Refresh",
            )
        } else {
            p.rect_filled(r, 5, rgb(22, 26, 28));
            stroke(p, r, 5, rgb(65, 61, 51));
            label(p, pos2(start, y + 21.), "MARKET CACHE", strong(11.), MUTED);
            p.circle_filled(pos2(r.right() - 17., y + 21.), 4., color);
            label(
                p,
                pos2(start, y + 48.),
                when,
                strong(if r.width() < 170. { 13. } else { 15. }),
                if stale && age.is_some() { AMBER } else { TEXT },
            );
            label(p, pos2(start, y + 72.), &status, body(13.), color);
            (
                rect(start, y + 34., r.width() - 26., 53.),
                rect(start, y + 97., r.width() - 26., 36.),
                "Refresh market",
            )
        };
        let mut hint = format!("Market cache · {status}\nLast refresh · {when}");
        if let Some(note) = &stamp.last_error {
            hint.push('\n');
            hint.push_str(note);
        }
        let info = ui.interact(summary, ui.scope_id().with("market-hint"), Sense::hover());
        info.widget_info(|| WidgetInfo::labeled(Role::Label, true, &hint));
        info.on_hover_text(hint);
        if button(
            ui,
            refresh,
            "cache-rail",
            action,
            false,
            !self.league.is_empty() && !busy && !self.league.eq_ignore_ascii_case("demo"),
        ) {
            self.refresh_market(ui.ctx());
        }
        if age.is_some() {
            ui.ctx().request_repaint_after(Duration::from_secs(60))
        }
    }
    pub(super) fn market_controls(&mut self, ui: &mut Ui, r: Rect) {
        let x = r.left() + 17.;
        let top = r.top() + 37.;
        let edge = r.right() - 17.;
        if self.page == Page::Cache {
            let narrow = r.width() < 800.;
            let info = self.market.status.as_ref();
            let fields = [
                ("UNIQUE NAMES", info.map(|v| v.unique_index)),
                ("FRESH PRICES", info.map(|v| v.unique_prices)),
                ("BASES 60+", info.map(|v| v.bases)),
                ("SAMPLED", info.map(|v| v.bases_with_recent_samples)),
                ("CURRENCIES", info.map(|v| v.exchange_count)),
            ];
            let end = edge - if narrow { 139. } else { 158. };
            let count = if narrow { 4 } else { 5 };
            let width = (end - x) / count as f32;
            for (i, (key, value)) in fields.into_iter().enumerate() {
                if narrow && i == 3 {
                    continue;
                }
                let pos = x + (if narrow && i == 4 { 3 } else { i }) as f32 * width;
                label(
                    ui.painter(),
                    pos2(pos, r.top() + 23.),
                    key,
                    strong(if width < 105. { 10. } else { 11. }),
                    MUTED,
                );
                label(
                    ui.painter(),
                    pos2(pos, r.top() + 56.),
                    value.map(|n| n.to_string()).unwrap_or_else(|| "–".into()),
                    serif(24.),
                    PAPER,
                );
            }
            let w = edge - end;
            if button(
                ui,
                rect(end, r.top() + 10., w, 33.),
                "refresh-now",
                "Refresh market",
                true,
                !self.market.busy(&self.league) && !self.league.eq_ignore_ascii_case("demo"),
            ) {
                self.refresh_market(ui.ctx());
            }
            if button(
                ui,
                rect(end, r.top() + 49., w, 31.),
                "import-prices",
                "Import snapshot",
                false,
                !self.busy,
            ) {
                self.market.import_open = true
            }
            return;
        }
        let base = self.page == Page::Bases;
        let buttons = if base {
            if r.width() > 805. { 409. } else { 339. }
        } else {
            158.
        };
        let edit = rect(x, top, edge - x - buttons - 16., 35.);
        field(
            ui,
            edit,
            match self.page {
                Page::Exchange => "CURRENCY, MATERIAL OR CODE",
                Page::Bases => "BASE OR CLASS",
                _ => "ITEM OR BASE NAME",
            },
        );
        let mut query = self.selection.query.clone();
        let response = text_input(ui, edit, "market-search", &mut query, "Search the index");
        if response.changed() {
            self.order = None;
            self.selection.filter(query);
            if self.format != Format::Table {
                self.set_format(self.format)
            }
        }
        if !self.dialog_open() && ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            response.request_focus();
        }
        if base {
            let step = (buttons - 100.) / 3.;
            let start = edge - buttons;
            let mut filter = self.market.filter;
            let levels = std::iter::once((None, "Auto".into()))
                .chain((60..=100).map(|n| (Some(n), n.to_string())))
                .collect::<Vec<_>>();
            let area = rect(start, top, step - 9., 35.);
            field(ui, area, "ITEM LVL");
            choice(ui, area, "level", &mut filter.level, &levels, "Auto");
            for (i, title, current, max) in [
                (1., "QUALITY", &mut filter.quality, 100),
                (2., "SOCKETS", &mut filter.sockets, 6),
            ] {
                let area = rect(start + i * step, top, step - 9., 35.);
                field(ui, area, title);
                let options = (0..=max)
                    .map(|n| {
                        (
                            n,
                            if n == 0 {
                                "Any".into()
                            } else {
                                format!("{n}+")
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                choice(ui, area, title, current, &options, "Any");
            }
            if filter != self.market.filter {
                self.market.filter = filter;
                self.selection.page = 0;
                self.table = Table::default();
                self.order = None;
                self.set_format(self.format);
                self.load_market(ui.ctx())
            }
            let get = if self.market.catalog_missing {
                "Get data"
            } else {
                "Update data"
            };
            if button(
                ui,
                rect(edge - 99., top, 99., 35.),
                "get-data",
                get,
                self.market.catalog_missing,
                !self.busy,
            ) {
                self.market_task(ui.ctx(), Task::Catalog)
            }
        } else if button(
            ui,
            rect(edge - buttons, top, buttons, 35.),
            "clear-market",
            "Clear search",
            true,
            !self.selection.query.is_empty(),
        ) {
            self.selection.filter(String::new());
            self.order = None;
            self.set_format(self.format);
            response.request_focus()
        }
    }

    pub(super) fn market_dialogs(&mut self, ctx: &Context) {
        if self.market.import_open {
            let mut import = false;
            let close = modal(
                ctx,
                Id::unique("market-import"),
                "Import local market data",
                Some("Cancel"),
                |ui| {
                    ui.label("Use a dated market snapshot, unique price list or exchange overview for the selected league.");
                    ui.label(RichText::new(format!("League · {}", self.league)).color(GOLD));
                    let input = ui.add(
                        TextEdit::singleline(&mut self.market.path)
                            .desired_width(f32::INFINITY)
                            .hint_text("Path to a JSON snapshot"),
                    );
                    identify(&input, "Market snapshot path");
                    ui.label(
                        "A local import leaves your existing daily refresh setting unchanged.",
                    );
                    if let Some(Err(message)) = &self.notice {
                        ui.colored_label(BAD, message);
                    }
                    import = ui
                        .add_enabled(
                            !self.busy && !self.market.path.trim().is_empty(),
                            primary("Import snapshot"),
                        )
                        .clicked();
                },
            );
            if close {
                self.market.import_open = false;
            } else if import {
                self.market_task(
                    ctx,
                    Task::Import(self.market.path.trim().trim_matches('"').to_owned()),
                );
            }
        }
        let Some(form) = self.market.quote.as_mut() else {
            return;
        };
        let (mut save, mut reset) = (false, false);
        let close = modal(
            ctx,
            Id::unique("quote"),
            "Two-sided quote",
            Some("Cancel"),
            |ui| {
                ui.label(
                    RichText::new(format!("{} · {}", form.name, self.league))
                        .font(serif(20.))
                        .color(PAPER),
                );
                ui.label("Enter Ex per unit, or a ratio like 5/20 for five Ex per twenty units.");
                ui.columns(2, |cols| {
                    cols[0].label("Buy · Ex paid");
                    identify(
                        &cols[0].text_edit_singleline(&mut form.buy),
                        "Buy quote in Ex",
                    );
                    cols[1].label("Sell · Ex received");
                    identify(
                        &cols[1].text_edit_singleline(&mut form.sell),
                        "Sell quote in Ex",
                    );
                });
                let valid = match exchange::Prices::parse(&form.buy, &form.sell) {
                    Ok(prices) => {
                        ui.colored_label(
                            TEAL,
                            format!(
                                "Midpoint · {} Ex per unit",
                                price::display(prices.midpoint())
                            ),
                        );
                        true
                    }
                    Err(e) => {
                        if form.buy.is_empty() || form.sell.is_empty() {
                            ui.label("Enter two positive prices.");
                        } else {
                            ui.colored_label(AMBER, e.to_string());
                        }
                        false
                    }
                };
                ui.label("Overrides automatic prices in this league for 24 hours. Balances and spending plans stay unchanged.");
                if let Some(Err(message)) = &self.notice {
                    ui.colored_label(BAD, message);
                }
                ui.horizontal_wrapped(|ui| {
                    save = ui
                        .add_enabled(valid && !self.busy, primary("Save midpoint"))
                        .clicked();
                    reset = ui
                        .add_enabled(form.exists && !self.busy, Button::new("Use automatic rate"))
                        .clicked();
                });
            },
        );
        if close {
            self.market.quote = None
        } else if save || reset {
            let task = Task::Quote(form.clone(), reset);
            self.market_task(ctx, task)
        }
    }
}
