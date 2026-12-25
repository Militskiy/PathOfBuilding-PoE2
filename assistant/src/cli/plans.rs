use super::{
    json_text,
    profiles::{Target, read_json},
};
use crate::{
    analysis,
    engine::{self, Runtime, worker::Worker},
    input, item, money,
    optimizer::{self, Options},
    plans::{
        self, Plan,
        budget::{Source, Terms},
        filters, offers, queue,
    },
    profiles,
    runes::Book,
    snapshots::{Origin, Snapshot},
    stash, storage, trade,
};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Check owned alternatives and prepare uncapped Instant Buyout discovery.
    TradePlan(Draft),
    /// Edit filters, import an explicit list or review the next search.
    Search(Search),
    /// Record, reprice or withdraw a player-supplied offer.
    Offer(Offer),
    /// Record an actual payment, without deducting a guessed wallet balance.
    Purchase {
        #[command(flatten)]
        target: Target,
        label: String,
        listing_id: String,
        #[arg(long,num_args=1..,required=true)]
        paid: Vec<String>,
        #[arg(long)]
        equip: Option<String>,
    },
    /// Compare accepted stash items and purchases with no new spending.
    Owned {
        #[command(flatten)]
        target: Target,
        #[arg(long,num_args=1..,required=true)]
        slots: Vec<String>,
        #[command(flatten)]
        limits: Limits,
    },
    /// Evaluate item replacements with sockets ignored in the affected slots.
    Rank {
        #[command(flatten)]
        target: Target,
        label: String,
        #[arg(long)]
        use_cached_rates: bool,
        #[command(flatten)]
        limits: Limits,
    },
    /// Include current equipment with improved runes, owned and market options.
    Loadout(Loadout),
    /// Compare both the socket-free gear shortlist and final legal layouts.
    Optimize(Loadout),
}

#[derive(Debug, Args)]
pub struct Draft {
    #[command(flatten)]
    target: Target,
    label: String,
    #[arg(long)]
    estimates: bool,
    #[arg(long)]
    skill: Option<String>,
    #[arg(long,num_args=1..,required=true)]
    slots: Vec<String>,
    #[arg(long)]
    future_level: Option<u32>,
    #[arg(long)]
    filters: Option<PathBuf>,
    #[arg(long, default_value = "ex")]
    unit: String,
    #[arg(long,num_args=1..)]
    rate: Vec<String>,
    #[arg(long)]
    rates_at: Option<String>,
    #[arg(long)]
    convert: bool,
    #[command(flatten)]
    money: Funds,
    #[arg(long, conflicts_with = "replace")]
    preview: bool,
    #[arg(long)]
    replace: bool,
}
#[derive(Debug, Args, Default)]
pub struct Funds {
    #[arg(long)]
    pub cap: Option<String>,
    #[arg(long,num_args=1..)]
    pub balance: Vec<String>,
    #[arg(long,num_args=1..)]
    pub reserve: Vec<String>,
}
impl Funds {
    pub fn apply(&self, budget: &mut Terms) -> Result<()> {
        if !self.balance.is_empty() {
            budget.balances = Source::Fixed(money::quoted(&self.balance)?);
            budget.balance_source = Some("supplied".into());
        }
        if let Some(raw) = &self.cap {
            let cap = money::parse(raw)?;
            budget.cap = Some(budget.cap.map_or(cap, |n| cap.min(n)));
        }
        for (code, v) in money::quoted(&self.reserve)? {
            let n = budget.reserve.entry(code).or_default();
            *n = (*n).max(v);
        }
        Ok(())
    }
}
#[derive(Debug, Args)]
#[command(group=clap::ArgGroup::new("mode").args(["file","filters","links","checked","queue"]))]
pub struct Search {
    #[command(flatten)]
    target: Target,
    label: String,
    /// Explicitly replace a saved plan and its observations during file import.
    #[arg(long, requires = "file")]
    replace: bool,
    #[arg(long)]
    file: Option<PathBuf>,
    #[arg(long)]
    filters: Option<PathBuf>,
    #[arg(long,num_args=0..)]
    links: Option<Vec<String>>,
    #[arg(long)]
    queue: bool,
    #[arg(long, requires = "matches", conflicts_with = "fresh_market")]
    checked: Option<String>,
    #[arg(long, requires = "checked")]
    matches: Option<u32>,
    #[arg(long, requires = "checked")]
    observed_at: Option<String>,
    #[arg(long,conflicts_with_all=["links","queue","checked"])]
    open: bool,
    #[arg(long)]
    fresh_market: bool,
}
#[derive(Debug, Args)]
pub struct Offer {
    #[command(flatten)]
    target: Target,
    label: String,
    listing_id: String,
    #[arg(long)]
    file: Option<PathBuf>,
    #[arg(long)]
    price: Option<String>,
    #[arg(long)]
    currency: Option<String>,
    #[arg(long,num_args=1..)]
    slots: Vec<String>,
    #[arg(long)]
    observed_at: Option<String>,
    #[arg(long, visible_alias = "trade-url")]
    url: Option<String>,
    #[arg(long)]
    update: bool,
    #[arg(long,conflicts_with_all=["file","price","currency","slots","observed_at","url","update"])]
    withdraw: bool,
}
#[derive(Debug, Args)]
pub struct Limits {
    #[arg(long)]
    estimates: bool,
    #[arg(long)]
    skill: Option<String>,
    #[arg(long)]
    finalists: Option<usize>,
    #[arg(long, default_value_t = 128)]
    simulation_limit: usize,
    #[arg(long, default_value_t = 100000)]
    combination_limit: usize,
    #[arg(long)]
    exhaustive: bool,
    #[arg(long)]
    fresh_market: bool,
}
impl Limits {
    fn options(&self, default: usize) -> Options {
        Options {
            skill: self.skill.clone(),
            finalists: self.finalists.unwrap_or(default),
            simulation_limit: self.simulation_limit,
            combination_limit: self.combination_limit,
            exhaustive: self.exhaustive,
            fresh_market: self.fresh_market,
            ..Default::default()
        }
    }
}
#[derive(Debug, Args)]
pub struct Loadout {
    #[command(flatten)]
    target: Target,
    label: Option<String>,
    #[command(flatten)]
    limits: Limits,
    #[command(flatten)]
    money: Funds,
    #[arg(long,num_args=1..)]
    slots: Vec<String>,
    #[arg(long,num_args=1..)]
    rune_slots: Vec<String>,
    #[arg(long,num_args=1..)]
    runes: Vec<String>,
    #[arg(long,num_args=1..)]
    minimum: Vec<String>,
    #[arg(long,num_args=1..)]
    buffer: Vec<String>,
    #[arg(long)]
    no_speed_loss: bool,
    #[arg(long,num_args=1..)]
    protect: Vec<String>,
    #[arg(long,num_args=1..)]
    protect_effect: Vec<String>,
    #[arg(long)]
    add_sockets: bool,
    #[arg(long)]
    replace_runes: bool,
    #[arg(long,num_args=1..)]
    stock: Vec<String>,
    #[arg(long,num_args=1..)]
    keep_stock: Vec<String>,
    #[arg(long,num_args=1..)]
    material_price: Vec<String>,
}
pub fn floors(tokens: &[String], buffer: bool) -> Result<item::Stats> {
    let mut out = item::Stats::new();
    for token in tokens {
        let (key, value) = token.split_once('=').context("Supply STAT=VALUE")?;
        let n = value.parse::<f64>()?;
        ensure!(
            !key.trim().is_empty() && key.len() < 128 && n.is_finite() && n.abs() < 1e12,
            "Use finite stat targets"
        );
        let add = |out: &mut item::Stats, k: &str| -> Result<()> {
            ensure!(
                !buffer || n >= 0. && analysis::RESISTANCES.contains(&k),
                "Use nonnegative resistance buffers"
            );
            out.insert(k.to_owned(), n);
            Ok(())
        };
        if key == "elemental" {
            for k in ["fire", "cold", "lightning"] {
                add(&mut out, k)?;
            }
        } else {
            add(&mut out, key)?;
        }
    }
    Ok(out)
}
pub fn calculator(
    home: &Path,
    s: &Snapshot,
    estimates: bool,
    mut task: impl FnMut(Option<&mut Worker>) -> Result<Value>,
) -> Result<Value> {
    if estimates || s.body.origin == Origin::Manual {
        return task(None);
    }
    match Runtime::default().run(home, |worker| task(Some(worker))) {
        Err(e) if e.is::<engine::Unavailable>() => {
            let mut out = task(None)?;
            if out.get("warnings").is_none() {
                out["warnings"] = json!([]);
            }
            if let Some(rows) = out["warnings"].as_array_mut() {
                rows.push(json!(e.to_string()))
            }
            Ok(out)
        }
        value => value,
    }
}
struct ContextData<'a> {
    home: &'a Path,
    db: &'a mut Connection,
    s: Snapshot,
    at: i64,
    book: Book,
}
impl ContextData<'_> {
    fn run(&self, plan: &Plan, options: &Options, estimates: bool, both: bool) -> Result<Value> {
        let req = optimizer::Request {
            db: self.db,
            s: &self.s,
            book: &self.book,
            plan,
            options,
            at: self.at,
        };
        calculator(self.home, &self.s, estimates, |w| {
            if both { req.optimize(w) } else { req.run(w) }
        })
    }
    fn owned(
        &self,
        slots: &[String],
        skill: Option<String>,
        worker: Option<&mut Worker>,
    ) -> Result<Value> {
        let s = &self.s;
        let options = Options {
            skill,
            ..Default::default()
        };
        let plan = Plan::owned(s, slots.to_vec())?;
        optimizer::Request {
            db: self.db,
            s,
            book: &self.book,
            plan: &plan,
            options: &options,
            at: self.at,
        }
        .run(worker)
    }
    fn loadout(&self, args: Loadout, both: bool) -> Result<Value> {
        ensure!(
            !both || args.label.is_some(),
            "Specify a saved plan for optimize"
        );
        let mut plan = if let Some(label) = &args.label {
            let p = plans::get(self.db, &self.s, label)?;
            ensure!(
                args.slots.is_empty() || p.slots == args.slots,
                "Use the saved plan's slots or omit the label"
            );
            p
        } else {
            Plan {
                league: self.s.league.clone(),
                slots: args.slots,
                ..Default::default()
            }
        };
        args.money.apply(&mut plan.budget)?;
        let mut options = args.limits.options(3);
        options.sockets = Some(optimizer::Sockets {
            rune_slots: args.rune_slots,
            runes: args.runes,
            add_sockets: args.add_sockets,
            replace_runes: args.replace_runes,
            stock: stash::counts(&args.stock)?,
            keep_stock: stash::counts(&args.keep_stock)?,
            material_price: money::quoted(&args.material_price)?,
            protect: args.protect.into_iter().collect(),
            protect_effect: args.protect_effect.into_iter().collect(),
            no_speed_loss: args.no_speed_loss,
            minimum: floors(&args.minimum, false)?,
            buffer: floors(&args.buffer, true)?,
        });
        self.run(&plan, &options, args.limits.estimates, both)
    }
    fn draft(&mut self, args: Draft) -> Result<Value> {
        let s = &self.s;
        plans::token(&args.label)?;
        let mut budget = Terms {
            unit: item::currency(&args.unit)?,
            rates: money::quoted(&args.rate)?,
            rates_at: args.rates_at,
            convert: args.convert,
            ..Default::default()
        };
        ensure!(
            budget.rates.is_empty() == budget.rates_at.is_none(),
            "Supply --rates-at with --rate"
        );
        args.money.apply(&mut budget)?;
        let resolved = budget.resolve(self.db, &s.league, self.at)?;
        let mut plan = Plan {
            league: s.league.clone(),
            slots: args.slots,
            budget,
            ..Default::default()
        };
        let layout = plans::check_slots(s, &plan.slots)?;
        let opt = analysis::Options {
            slots: plan.slots.clone(),
            skill: args.skill.clone(),
            ..Default::default()
        };
        let mut report = calculator(self.home, s, args.estimates, |mut w| {
            let owned = self.owned(&plan.slots, args.skill.clone(), w.as_deref_mut())?;
            let report = analysis::analyze(self.db, s, &self.book, &opt, w, self.at)?;
            let filters = filters::initialize(
                self.db,
                s,
                &mut plan,
                &report,
                &self.book,
                args.future_level,
                self.at,
            )?;
            let mut a = serde_json::to_value(report)?;
            a["owned_first"] = owned;
            a["filters"] = filters;
            Ok(a)
        })?;
        let filters = report["filters"].take();
        if let Some(path) = args.filters {
            plan.assisted
                .patch(&plan.slots, &layout, &s.league, &read_json(&path)?)?;
        }
        let searches = filters::searches(s, &plan, &resolved)?;
        let queue = queue::build(&plan, &searches, self.at, false, &Default::default())?;
        let mut links = json!({});
        for (slot, search) in &searches.current {
            if let Some(url) = &search.links.discovery_url {
                links[slot] = json!(url);
            }
        }
        if !args.preview {
            plans::save(self.db, s, &args.label, &plan, args.replace, self.at)?;
        }
        let first = plan.slots.iter().find_map(|k| links.get(k));
        Ok(
            json!({"character":s.name,"league":s.league,"label":args.label,"slots":plan.slots,"saved":!args.preview,
            "trade_links":links,"trade_url":first,"market_queue":queue,"mode":report["mode"],"skill":report["skill"],"warnings":report["warnings"],
            "owned_first":report["owned_first"].take(),"filters":filters,"searches":searches,"budget":resolved.resolved,
            "spendable":resolved.left,"unconfirmed":resolved.unconfirmed,"price_limit":resolved.ceiling(),"unit":resolved.unit,
            "missing_rates":resolved.missing(),"rates_stale":resolved.stale,"availability_verified":false,
            "guidance":"Check owned copies first. Review uncapped Instant Buyout results, record visible counts and recheck finalists before purchase."}),
        )
    }
    fn search(&mut self, args: Search) -> Result<Value> {
        let s = &self.s;
        let mut plan = if let Some(file) = &args.file {
            Plan::import(read_json(file)?, s, self.at)?
        } else {
            plans::get(self.db, s, &args.label)?
        };
        if let Some(ids) = args.links {
            return Ok(
                json!({"character":s.name,"league":s.league,"label":args.label,"snapshot":storage::timestamp(s.synced),
                "offer_links":plan.links(s,&ids,self.at)?,"freshness":profiles::freshness(self.db,s,self.at)?}),
            );
        }
        if let Some(path) = &args.filters {
            let layout = plans::check_slots(s, &plan.slots)?;
            plan.assisted
                .patch(&plan.slots, &layout, &s.league, &read_json(path)?)?;
        }
        let budget = plan.budget.resolve(self.db, &s.league, self.at)?;
        let searches = filters::searches(s, &plan, &budget)?;
        if let Some(url) = &args.checked {
            let stamp = args
                .observed_at
                .as_deref()
                .map(storage::parse_time)
                .transpose()?
                .unwrap_or(self.at);
            queue::observe(
                &mut plan,
                &searches,
                url,
                args.matches.context("Supply --matches")?,
                stamp,
                self.at,
            )?;
        }
        if args.file.is_some() || args.filters.is_some() || args.checked.is_some() {
            plans::save(self.db, s, &args.label, &plan, args.replace, self.at)?;
        }
        let (active, _) = plan.exclude_paid(self.db, s, self.at)?;
        let queue = queue::build(
            &active,
            &searches,
            self.at,
            args.fresh_market,
            &Default::default(),
        )?;
        let mut result = json!({"character":s.name,"league":s.league,"label":args.label,"market_queue":queue,"linked_build":"cached",
            "freshness":profiles::freshness(self.db,s,self.at)?});
        if args.queue || args.checked.is_some() {
            return Ok(result);
        }
        result["owned_first"] = self.owned(&plan.slots, None, None)?;
        result["search"] = plan.display()?;
        result["suggested_filters"] = json!(profiles::profile(self.db, s)?);
        result["offer_links"] = plan.links(s, &[], self.at)?;
        result["searches"] = json!(searches);
        if args.open {
            let mut seen = std::collections::BTreeSet::new();
            for url in searches
                .all()
                .filter_map(|(_, _, s)| s.links.discovery_url.as_deref())
                .chain(plan.search_urls.iter().map(String::as_str))
            {
                if seen.insert(trade::search_key(url, &s.league)?) {
                    trade::open(url, &s.league)?;
                }
            }
        }
        Ok(result)
    }
    fn offer(&mut self, args: Offer) -> Result<Value> {
        let s = &self.s;
        let mut plan = plans::get(self.db, s, &args.label)?;
        let change = if args.withdraw {
            None
        } else {
            let unit = item::currency(&args.currency.context("Supply --currency")?)?;
            let price = money::parse(&args.price.context("Supply --price")?)?;
            Some(offers::Change {
                raw: args
                    .file
                    .as_ref()
                    .map(|p| input::read_text(p, 32768))
                    .transpose()?,
                price: [(unit, price)].into(),
                observed: args
                    .observed_at
                    .as_deref()
                    .map(storage::parse_time)
                    .transpose()?
                    .unwrap_or(self.at),
                url: args.url,
                slots: args.slots,
                update: args.update,
            })
        };
        let mut result = plan.edit(s, &args.listing_id, change, self.at)?;
        plans::save(self.db, s, &args.label, &plan, false, self.at)?;
        result["label"] = json!(args.label);
        Ok(result)
    }
}
impl Command {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let (target, write) = match &self {
            Self::TradePlan(a) => (&a.target, !a.preview),
            Self::Search(a) => (
                &a.target,
                a.file.is_some() || a.checked.is_some() || a.filters.is_some(),
            ),
            Self::Offer(a) => (&a.target, true),
            Self::Purchase { target, .. } => (target, true),
            Self::Rank { target, .. } | Self::Owned { target, .. } => (target, false),
            Self::Loadout(a) | Self::Optimize(a) => (&a.target, false),
        };
        let mut db = storage::open(home, write)?;
        let s = target.read(&db)?;
        let mut ctx = ContextData {
            home,
            db: &mut db,
            s,
            at,
            book: if matches!(
                self,
                Self::Offer(_) | Self::Purchase { .. } | Self::Search(_)
            ) {
                Book::offline()
            } else {
                Book::open(home)?
            },
        };
        let result = match self {
            Self::TradePlan(a) => ctx.draft(a)?,
            Self::Search(a) => ctx.search(a)?,
            Self::Offer(a) => ctx.offer(a)?,
            Self::Purchase {
                label,
                listing_id,
                paid,
                equip,
                ..
            } => offers::purchase(
                ctx.db,
                &ctx.s,
                &label,
                &listing_id,
                &money::quoted(&paid)?,
                equip.as_deref(),
                at,
            )?,
            Self::Owned { slots, limits, .. } => ctx.run(
                &Plan::owned(&ctx.s, slots)?,
                &limits.options(10),
                limits.estimates,
                false,
            )?,
            Self::Rank {
                label,
                limits,
                use_cached_rates,
                ..
            } => {
                let mut options = limits.options(3);
                options.use_cached_rates = use_cached_rates;
                ctx.run(
                    &plans::get(ctx.db, &ctx.s, &label)?,
                    &options,
                    limits.estimates,
                    false,
                )?
            }
            Self::Loadout(a) => ctx.loadout(a, false)?,
            Self::Optimize(a) => ctx.loadout(a, true)?,
        };
        json_text(&result)
    }
}

#[derive(Debug, clap::Args)]
pub struct Craft {
    #[command(flatten)]
    pub sim: super::characters::Sim,
    #[arg(long, conflicts_with = "skill")]
    pub estimates: bool,
    #[command(flatten)]
    pub options: crate::craft::Options,
}
impl Craft {
    pub fn call(self, home: &std::path::Path, at: i64) -> Result<String> {
        let db = crate::storage::open(home, false)?;
        let s = self.sim.who.read(home)?;
        let catalog = crate::catalog::open(home)?;
        let req = crate::craft::Request {
            db: &db,
            s: &s,
            catalog: catalog.as_ref(),
            options: &self.options,
            skill: self.sim.skill.as_deref(),
            at,
        };
        super::json_text(&calculator(home, &s, self.estimates, |w| req.run(w))?)
    }
}

#[derive(Debug, Args)]
pub struct Progress {
    #[command(flatten)]
    sim: super::characters::Sim,
    #[arg(long)]
    to_level: u32,
    #[arg(long, conflicts_with = "slots")]
    search: Option<String>,
    #[arg(long,num_args=1..)]
    slots: Vec<String>,
    #[arg(long)]
    options: Option<PathBuf>,
    #[arg(long, default_value_t = 0)]
    unspent_points: u32,
    #[arg(long)]
    support_sockets: Option<usize>,
    #[command(flatten)]
    funds: Funds,
    #[arg(long, default_value_t = 8)]
    per_kind: usize,
    #[arg(long, default_value_t = 6)]
    max_actions: usize,
    #[arg(long)]
    estimates: bool,
}
impl Progress {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let db = storage::open(home, false)?;
        let s = self.sim.who.read(home)?;
        let mut plan = if let Some(label) = &self.search {
            plans::get(&db, &s, label)?
        } else {
            let slots = if self.slots.is_empty() {
                profiles::active_slots(&crate::build::Layout::from_xml(&s.current_xml()?)?)
            } else {
                self.slots
            };
            Plan {
                league: s.league.clone(),
                slots,
                ..Default::default()
            }
        };
        self.funds.apply(&mut plan.budget)?;
        let options = crate::progression::Options {
            target: self.to_level,
            unspent: self.unspent_points,
            sockets: self.support_sockets,
            per_kind: self.per_kind,
            actions: self.max_actions,
            skill: self.sim.skill,
            choices: self
                .options
                .as_deref()
                .map(read_json)
                .transpose()?
                .unwrap_or_default(),
        };
        let req = crate::progression::Request {
            db: &db,
            s: &s,
            plan: &plan,
            options: &options,
            at,
        };
        let mut out = calculator(home, &s, self.estimates, |w| req.run(w))?;
        out["search"] = json!(self.search);
        json_text(&out)
    }
}
