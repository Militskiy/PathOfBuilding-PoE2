//! Windows front end. All I/O is dispatched away from egui's paint pass.
mod crafting;
mod dialogs;
mod grid;
mod market;
mod panels;
#[cfg(test)]
mod render;
mod theme;
mod updates;
mod upgrade;
use crate::{
    input::WindowsHistory,
    loot::{self, Options, Source, history},
    price::Observation,
    report::{Row, Selection, Table},
    storage,
};
use anyhow::{Context as _, Result};
use eframe::egui::{self, *};
use std::sync::Arc;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Quick,
    Upgrade,
    History,
    Uniques,
    Bases,
    Exchange,
    Cache,
    Crafting,
    Account,
}
impl Page {
    pub const ALL: [Self; 9] = [
        Self::Quick,
        Self::Upgrade,
        Self::History,
        Self::Uniques,
        Self::Bases,
        Self::Exchange,
        Self::Cache,
        Self::Crafting,
        Self::Account,
    ];
    // Keep the keyboard order stable while grouping workspace and market pages.
    const NAV: [usize; 9] = [0, 1, 2, 7, 8, 3, 4, 5, 6];
    fn is_market(self) -> bool {
        matches!(
            self,
            Self::Uniques | Self::Bases | Self::Exchange | Self::Cache
        )
    }
    fn market_search(self) -> bool {
        matches!(self, Self::Uniques | Self::Bases | Self::Exchange)
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Quick => "Quick Loot",
            Self::Upgrade => "Upgrade Check",
            Self::History => "Loot History",
            Self::Uniques => "Unique Prices",
            Self::Bases => "Crafting Bases",
            Self::Exchange => "Currency Exchange",
            Self::Cache => "Market Cache",
            Self::Crafting => "Crafting",
            Self::Account => "Account",
        }
    }
    fn subtitle(self) -> &'static str {
        match self {
            Self::Quick => "Sort drops by trade value and crafting potential.",
            Self::Upgrade => "Compare drops against your equipped gear.",
            Self::History => "Find saved drops and compare their rolls.",
            Self::Uniques => "Compare unique items, variants and reviewed asking prices.",
            Self::Bases => "Find crafting bases by type and exact item level.",
            Self::Exchange => "Compare completed trades and two-sided quotes.",
            Self::Cache => "Review local coverage, sources and freshness.",
            Self::Crafting => "Choose exact modifiers and plan the next step on a copy.",
            Self::Account => "Sign in, load a character and manage saved builds.",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Feed {
    #[default]
    History,
    Last,
    File,
    Batch,
    Recent,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Save {
    #[default]
    New,
    All,
    ReadOnly,
    Private,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Prices {
    #[default]
    Daily,
    Local,
    Disabled,
    Prepare,
    All,
}
#[derive(Clone, Default)]
struct Form {
    feed: Feed,
    save: Save,
    prices: Prices,
    path: String,
    last: String,
    batch: String,
    owner: String,
}
impl Form {
    fn request(&self, league: &str) -> Result<(Options, Source)> {
        let last = if self.last.trim().is_empty() {
            None
        } else {
            Some(
                self.last
                    .trim()
                    .parse::<usize>()
                    .context("Enter a positive number of copies")?,
            )
        };
        let source = match self.feed {
            Feed::History | Feed::Last => Source::History,
            Feed::File => {
                anyhow::ensure!(
                    !self.path.trim().is_empty(),
                    "Enter the path to a UTF-8 item file"
                );
                Source::File(self.path.trim().trim_matches('"').into())
            }
            Feed::Batch => Source::Batch(
                self.batch
                    .trim()
                    .parse()
                    .context("Enter a pending batch ID")?,
            ),
            Feed::Recent => Source::Recent(u32::try_from(last.unwrap_or(25))?),
        };
        let replay = source.replay();
        let private = self.save == Save::Private && !replay;
        let opt = Options {
            league: Some(league.into()),
            record: matches!(self.save, Save::New | Save::All) && !replay,
            full_history: self.save == Save::All && !replay,
            private,
            read_only: self.save == Save::ReadOnly || replay,
            offline: private || self.prices == Prices::Local,
            no_prices: self.prices == Prices::Disabled,
            last: if self.feed == Feed::Last { last } else { None },
            checks: if self.prices == Prices::All && !private {
                loot::Checks::All
            } else {
                loot::Checks::Automatic
            },
            ..Default::default()
        };
        Ok((opt, source))
    }
}
enum Reply {
    Startup(Vec<String>),
    Upgrade(Box<upgrade::Answer>),
    Crafting(Box<crafting::Answer>),
    CraftImpact(Box<crafting::ImpactAnswer>),
    CraftExport(crafting::Export),
    Table(Table),
    Quick(Table, Arc<(loot::Run, Options)>, bool),
    Market(Box<market::Loaded>),
    Message(String),
    Compared(Box<history::Comparison>),
    Recorded,
}
struct ResponseMsg {
    epoch: u64,
    result: Result<Reply, String>,
    elapsed: Duration,
}
#[derive(Default)]
struct SampleForm {
    key: String,
    url: String,
    broader: bool,
    asks: String,
    matches: String,
    fee: String,
    stamp: String,
}
impl SampleForm {
    fn observation(&self, league: &str) -> Result<Observation> {
        let number = |s: &str| {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                Ok::<_, anyhow::Error>(Some(
                    s.trim()
                        .parse::<u32>()
                        .context("Enter a non-negative whole number")?,
                ))
            }
        };
        Ok(Observation {
            league: league.into(),
            key: self.key.clone(),
            url: self.url.trim().to_owned(),
            broader: self.broader,
            asks: self.asks.split_whitespace().map(str::to_owned).collect(),
            observed_at: if self.stamp.trim().is_empty() {
                storage::timestamp(storage::now())
            } else {
                self.stamp.trim().into()
            },
            matches: number(&self.matches)?,
            gold_fee: number(&self.fee)?,
        })
    }
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Format {
    #[default]
    Table,
    Markdown,
    Json,
}
struct Assistant {
    home: PathBuf,
    banner: TextureHandle,
    page: Page,
    league: String,
    leagues: Vec<String>,
    new_league: String,
    choose: bool,
    form: Form,
    table: Table,
    order: Option<Vec<usize>>,
    batch: Option<Arc<(loot::Run, Options)>>,
    selection: Selection,
    format: Format,
    rendered: String,
    notice: Option<Result<String, String>>,
    row: Option<Row>,
    sample: Option<SampleForm>,
    comparison: Option<history::Comparison>,
    spending: String,
    sender: Sender<ResponseMsg>,
    receiver: Receiver<ResponseMsg>,
    epoch: u64,
    busy: bool,
    elapsed: Duration,
    upgrade_ids: Vec<i64>,
    upgrade: upgrade::Form,
    craft: crafting::Form,
    market: market::Market,
    market_sender: Sender<market::Message>,
    market_receiver: Receiver<market::Message>,
    updates: updates::Updates,
    report_open: bool,
    return_focus: Option<Id>,
}
impl Assistant {
    fn empty(ctx: &Context, home: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (market_sender, market_receiver) = mpsc::channel();
        Self {
            home,
            banner: theme::setup(ctx),
            page: Page::Quick,
            league: String::new(),
            leagues: vec![],
            new_league: String::new(),
            choose: false,
            form: Form::default(),
            table: Table::default(),
            order: None,
            batch: None,
            selection: Selection::default(),
            format: Format::Table,
            rendered: String::new(),
            notice: None,
            row: None,
            sample: None,
            comparison: None,
            spending: String::new(),
            sender,
            receiver,
            epoch: 0,
            busy: false,
            elapsed: Duration::ZERO,
            upgrade_ids: vec![],
            upgrade: upgrade::Form::default(),
            craft: Default::default(),
            market: Default::default(),
            market_sender,
            market_receiver,
            updates: Default::default(),
            report_open: false,
            return_focus: None,
        }
    }
    fn start(ctx: &Context, home: PathBuf) -> Self {
        let mut app = Self::empty(ctx, home);
        app.startup(ctx);
        app
    }
    fn startup(&mut self, ctx: &Context) {
        self.start_character_sync(ctx);
        self.job(ctx, |home| {
            Ok(Reply::Startup(storage::leagues(&storage::open(
                &home, false,
            )?)?))
        });
    }
    fn invalidate(&mut self) {
        self.craft.cancel.cancel();
        self.epoch = self.epoch.wrapping_add(1);
        self.busy = false;
        self.notice = None;
    }
    fn job(&mut self, ctx: &Context, task: impl FnOnce(PathBuf) -> Result<Reply> + Send + 'static) {
        self.invalidate();
        self.busy = true;
        let epoch = self.epoch;
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        let home = self.home.clone();
        let launch = std::thread::Builder::new()
            .name("assistant-request".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let start = Instant::now();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(home)))
                    .unwrap_or_else(|_| {
                        Err(anyhow::anyhow!(
                            "The local operation could not finish. Check the input and retry."
                        ))
                    })
                    .map_err(|e| e.to_string());
                let _ = sender.send(ResponseMsg {
                    epoch,
                    result,
                    elapsed: start.elapsed(),
                });
                ctx.request_repaint();
            });
        if launch.is_err() {
            self.busy = false;
            self.notice = Some(Err("Unable to start a local worker.".into()))
        }
    }
    fn set_league(&mut self, ctx: &Context, league: String) {
        if let Err(e) = crate::trade::league(&league) {
            self.notice = Some(Err(e.to_string()));
            return;
        }
        self.change_market(ctx, league);
        self.upgrade.reset_league();
        self.new_league.clear();
        self.choose = false;
        self.switch(ctx, self.page);
    }
    fn change_market(&mut self, ctx: &Context, league: String) {
        if self.league != league {
            self.craft.cancel.cancel();
            self.craft = Default::default()
        }
        self.market.clear();
        self.league = league;
        self.inspect_market(ctx);
        if !self.leagues.contains(&self.league) {
            self.leagues.push(self.league.clone())
        }
        self.upgrade_ids.clear();
        self.form.owner.clear();
    }
    fn switch(&mut self, ctx: &Context, page: Page) {
        self.upgrade
            .leave(matches!(page, Page::Account | Page::Upgrade));
        self.page = page;
        self.clear_results();
        if !self.league.is_empty() || page == Page::Account {
            self.preview(ctx)
        }
    }
    fn clear_results(&mut self) {
        self.invalidate();
        self.upgrade.cancel();
        self.batch = None;
        self.row = None;
        self.sample = None;
        self.comparison = None;
        self.report_open = false;
        self.market.quote = None;
        self.market.import_open = false;
        self.market.reload = false;
        self.selection = Selection::default();
        self.order = None;
        self.table = Table::default();
        self.set_format(Format::Table);
    }
    fn preview(&mut self, ctx: &Context) {
        let name = self.league.clone();
        let page = self.page;
        let owner = self.form.owner.clone();
        match page {
            Page::Quick
                if self
                    .market
                    .saved
                    .as_ref()
                    .is_some_and(|b| b.0.league == self.league) =>
            {
                self.batch = self.market.saved.clone();
                if let Some(batch) = &self.batch
                    && !self.market.repriceable()
                {
                    // A mixed report includes transient stacks, so retain its original snapshot.
                    self.table = Table::quick(&batch.0, true);
                } else {
                    self.reprice(ctx);
                }
            }
            Page::Quick => self.load_drops(
                ctx,
                Options {
                    league: Some(name),
                    read_only: true,
                    offline: true,
                    ..Default::default()
                },
                Source::Recent(25),
            ),
            Page::Upgrade | Page::Account => self.load_characters(ctx),
            Page::Crafting => self.crafting_resume(ctx),
            Page::History => self.job(ctx, move |home| {
                let h = history::list(&storage::open(&home, false)?, &name, &owner, "", u32::MAX)?;
                Ok(Reply::Table(Table::history(&h, storage::now())))
            }),
            _ => self.load_market(ctx),
        }
    }
    fn load_drops(&mut self, ctx: &Context, opt: Options, source: Source) {
        self.job(ctx, move |home| {
            let mut result = loot::run(&home, &opt, source, &mut WindowsHistory, storage::now())?;
            let due = crate::market::cache::Daily::schedule(&home, &opt, &mut result).is_some();
            Ok(Self::quick_reply(result, opt, due))
        })
    }
    fn quick_reply(result: loot::Run, opt: Options, due: bool) -> Reply {
        let mut view = Table::quick(&result, opt.writes() && !opt.no_prices);
        if result.source == "loot-history" {
            view.title = "Recent drops".into();
            view.summary = format!(
                "{} · {} saved · local preview",
                result.league,
                result.table.len()
            );
            if result.table.is_empty() {
                view.notes = vec![
                    "Check drops when you're ready. Clipboard history is read once per request."
                        .into(),
                ]
            }
        }
        Reply::Quick(view, Arc::new((result, opt)), due)
    }
    fn reprice(&mut self, ctx: &Context) {
        if let Some(batch) = self.batch.clone()
            && batch.0.league == self.league
            && batch.0.prices
        {
            self.job(ctx, move |home| {
                let result = loot::reprice(&home, &batch.0, &batch.1, storage::now())?;
                Ok(Self::quick_reply(result, batch.1.clone(), false))
            });
        }
    }
    fn pump(&mut self, ctx: &Context) {
        self.poll_updates(ctx);
        self.poll_market(ctx);
        self.poll_character_sync(ctx);
        while let Ok(msg) = self.receiver.try_recv() {
            if msg.epoch != self.epoch {
                continue;
            }
            self.elapsed = msg.elapsed;
            self.busy = false;
            match msg.result {
                Ok(Reply::Upgrade(message)) => self.upgrade_reply(ctx, *message),
                Ok(Reply::Crafting(answer)) => self.crafting_reply(*answer),
                Ok(Reply::CraftImpact(answer)) => self.impact_reply(*answer),
                Ok(Reply::CraftExport(doc)) => self.craft.export = Some(doc),
                Ok(Reply::Startup(choices)) => {
                    self.leagues = choices;
                    if let Some(first) = self.leagues.first().cloned() {
                        self.set_league(ctx, first)
                    }
                }
                Ok(Reply::Market(loaded)) => {
                    let (table, message) = self.market.accept(*loaded);
                    self.selection.retain(&table);
                    self.order = None;
                    self.table = table;
                    self.set_format(self.format);
                    if let Some(message) = message {
                        self.notice = Some(Ok(message))
                    }
                }
                Ok(Reply::Quick(t, batch, due)) => {
                    self.market.saved = (batch.0.prices
                        && batch.1.writes()
                        && !batch.0.table.is_empty()
                        && batch.0.league == self.league
                        && batch
                            .0
                            .table
                            .iter()
                            .all(|d| d.loot_id.is_some() || d.rarity == "Currency"))
                    .then(|| batch.clone());
                    self.market.daily = due;
                    if due {
                        ctx.request_repaint();
                    }
                    self.batch = Some(batch);
                    self.order = None;
                    self.selection.retain(&t);
                    self.table = t;
                    self.set_format(self.format);
                }
                Ok(Reply::Table(t)) => {
                    self.order = None;
                    self.selection.retain(&t);
                    self.table = t;
                    self.set_format(self.format);
                }
                Ok(Reply::Message(message)) => self.notice = Some(Ok(message)),
                Ok(Reply::Compared(c)) => {
                    self.spending.clear();
                    self.comparison = Some(*c);
                }
                Ok(Reply::Recorded) => {
                    self.sample = None;
                    self.row = None;
                    if self.page.is_market() {
                        self.load_market(ctx)
                    } else {
                        self.reprice(ctx)
                    };
                    self.notice = Some(Ok("Reviewed asks saved. Balances unchanged.".into()));
                }
                Err(message) => self.notice = Some(Err(message)),
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100))
        }
    }
    fn set_format(&mut self, fmt: Format) {
        self.format = fmt;
        self.rendered.clear();
        if fmt == Format::Table {
            return;
        }
        let mut view = self.table.clone();
        let order = self.selection.order(&self.table);
        let mut rows = std::mem::take(&mut view.rows);
        view.rows = order
            .into_iter()
            .map(|i| std::mem::take(&mut rows[i]))
            .collect();
        if !self.selection.query.is_empty() {
            view.retain_observations();
        }
        self.rendered = if fmt == Format::Markdown {
            view.markdown()
        } else {
            serde_json::to_string_pretty(&view).unwrap_or_default()
        };
    }
    fn selected(&self) -> Vec<i64> {
        self.table
            .rows
            .iter()
            .filter(|r| self.selection.ids.contains(&r.id))
            .filter_map(|r| r.loot_id)
            .collect()
    }
    fn compare(&mut self, ctx: &Context, ids: [i64; 2], cost: history::Spending) {
        let owner = self.form.owner.clone();
        let name = self.league.clone();
        self.job(ctx, move |home| {
            let mut db = storage::open(&home, cost != history::Spending::Show)?;
            let ids = if cost == history::Spending::Show {
                history::direction(&db, ids)?
            } else {
                ids
            };
            Ok(Reply::Compared(Box::new(history::compare(
                &mut db,
                &name,
                &owner,
                ids,
                cost,
                storage::now(),
            )?)))
        })
    }
    fn open_trade(&mut self, ctx: &Context, url: String) {
        let name = self.league.clone();
        self.job(ctx, move |_| {
            crate::trade::open(&url, &name)?;
            Ok(Reply::Message(
                "Instant Buyout search opened. No availability inferred.".into(),
            ))
        })
    }
    fn dialog_open(&self) -> bool {
        self.updates.open
            || self.report_open
            || self.upgrade.reviewing()
            || self.upgrade.details
            || self.row.is_some()
            || self.comparison.is_some()
            || self.market.quote.is_some()
            || self.market.import_open
            || self.choose
    }
    fn shortcuts(&mut self, ctx: &Context) {
        if self.dialog_open() || Popup::is_any_open(ctx) {
            return;
        }
        let digits = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        if let Some(i) = ctx.input_mut(|input| {
            digits
                .iter()
                .position(|key| input.consume_key(Modifiers::ALT, *key))
        }) {
            self.switch(ctx, Page::ALL[i]);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::ALT, Key::U)) {
            self.open_updates(ctx);
        }
    }
    fn draw(&mut self, ui: &mut Ui) {
        let was_open = self.dialog_open();
        let focus = ui.memory(|m| m.focused());
        self.pump(ui.ctx());
        self.shortcuts(ui.ctx());
        self.panels(ui);
        self.dialogs(ui.ctx());
        self.character_dialog(ui.ctx());
        self.market_dialogs(ui.ctx());
        self.update_dialog(ui.ctx());
        let open = self.dialog_open();
        if open && !was_open {
            self.return_focus = focus;
        }
        // egui blocks the underlying controls for one last pass after a
        // modal closes. Restore focus after those widgets register again.
        if !open && was_open {
            ui.ctx().request_repaint();
        } else if !open && let Some(id) = self.return_focus.take() {
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
        }
    }
}
impl eframe::App for Assistant {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui)
    }
}
pub fn launch(home: PathBuf) -> Result<()> {
    launch_with_recovery(home, false)
}
pub fn launch_with_recovery(home: PathBuf, damaged: bool) -> Result<()> {
    const TITLE: &str = "PoE2 Optimizer";
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(egui::IconData {
                rgba: include_bytes!(concat!(env!("OUT_DIR"), "/crest.rgba")).to_vec(),
                width: 64,
                height: 64,
            })
            .with_title(TITLE)
            .with_inner_size([1280., 828.])
            .with_min_inner_size([724., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        opts,
        Box::new(move |cc| {
            let mut app = Assistant::start(&cc.egui_ctx, home);
            if damaged {
                app.updates.recovery = true;
                app.open_updates(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|_| anyhow::anyhow!("Could not start the Windows renderer"))
}
#[cfg(test)]
mod preview;
