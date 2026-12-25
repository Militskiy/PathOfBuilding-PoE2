use super::json_text;
use crate::{
    input::{self, HistoryReader},
    item::Item,
    loot::{
        self, Checks, Options, Prefer, Source,
        history::{self, Spending},
    },
    price::{self, Observation},
    report::Table,
    score, storage, trade,
};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::json;
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Args, Default)]
pub struct Input {
    #[arg(long, group = "supplied")]
    pub file: Option<PathBuf>,
    #[arg(long)]
    pub history: bool,
    #[arg(long, group = "supplied")]
    pub batch: Option<i64>,
    #[arg(long,group="supplied",num_args=1..)]
    pub loot_id: Vec<i64>,
    #[arg(long, group = "supplied")]
    pub recent: Option<u32>,
    #[arg(long)]
    pub last: Option<usize>,
}
impl Input {
    pub fn source(self, shortcut: bool) -> Result<Source> {
        if let Some(path) = self.file {
            return Ok(Source::File(path));
        }
        if let Some(batch) = self.batch {
            return Ok(Source::Batch(batch));
        }
        if !self.loot_id.is_empty() {
            return Ok(Source::Ids(self.loot_id));
        }
        if let Some(n) = self.recent {
            return Ok(Source::Recent(n));
        }
        if self.history || shortcut {
            return Ok(Source::History);
        }
        bail!("Choose --history, --file, --batch, --loot-id or --recent")
    }
}
#[derive(Debug, Args)]
pub struct Quick {
    #[command(flatten)]
    pub input: Input,
    #[arg(long)]
    pub league: Option<String>,
    #[arg(long, default_value = "balanced")]
    pub prefer: Prefer,
    #[arg(long)]
    pub record: bool,
    #[arg(long)]
    pub private: bool,
    #[arg(long)]
    pub read_only: bool,
    #[arg(long)]
    pub offline: bool,
    #[arg(long)]
    pub no_prices: bool,
    #[arg(long, group = "scope")]
    pub incremental: bool,
    #[arg(long, group = "scope")]
    pub full_history: bool,
    #[arg(long, group = "view")]
    pub table: bool,
    #[arg(long, group = "view")]
    pub chat: bool,
    #[arg(long, group = "view")]
    pub brief: bool,
    #[arg(long, group = "queue")]
    pub live: bool,
    #[arg(long, group = "queue")]
    pub live_all: bool,
}
impl Quick {
    pub fn call(
        self,
        home: &Path,
        reader: &mut dyn HistoryReader,
        desktop: bool,
        shortcut: bool,
        at: i64,
        after: &mut Option<crate::market::cache::Daily>,
    ) -> Result<String> {
        let last = self.input.last;
        let source = self.input.source(shortcut)?;
        let brief = self.brief || shortcut && !self.chat && !self.table;
        let checks = if self.live_all {
            Checks::All
        } else if self.live {
            Checks::Leader
        } else if brief {
            Checks::None
        } else {
            Checks::Automatic
        };
        ensure!(
            !(self.live || self.live_all) || !(self.table || self.chat || brief),
            "Choose JSON to export the price queue"
        );
        let record =
            (self.record || shortcut && !source.replay()) && !self.private && !self.read_only;
        let opt = Options {
            league: self.league,
            record,
            read_only: self.read_only,
            private: self.private,
            offline: self.offline,
            no_prices: self.no_prices,
            last,
            incremental: self.incremental,
            full_history: self.full_history,
            prefer: self.prefer,
            checks,
            ..Default::default()
        };
        let mut result = loot::run(home, &opt, source, reader, at)?;
        *after = crate::market::cache::Daily::schedule(home, &opt, &mut result);
        if !desktop && !self.chat && !brief && !self.table {
            let mut output = result.json()?;
            output["cache_requested"] = json!(after.is_some());
            return json_text(&output);
        }
        let mut table = Table::quick(&result, opt.writes() && !self.no_prices);
        if after.is_some() {
            table
                .notes
                .push("Daily refresh requested. Showing the saved snapshot.".into())
        }
        if desktop {
            let mut packet = table.packet()?;
            packet["cache_requested"] = json!(after.is_some());
            return json_text(&packet);
        }
        if self.table {
            return Ok(table.markdown());
        }
        // Only explicitly recorded equipment goes in a companion file.
        // Stack rows stay visible in the immediate terminal response.
        let mut sheet = table.clone();
        sheet.rows.retain(|row| row.loot_id.is_some());
        if !record
            || sheet.rows.len() < 2
            || !result.price_checks.is_empty()
            || (!brief && sheet.rows.iter().filter(|row| row.search.is_some()).count() < 2)
        {
            return Ok(table.markdown());
        }
        let path = match save_report(home, &sheet.markdown()) {
            Ok(p) => p,
            Err(e) => {
                return Ok(format!(
                    "Could not save a companion report ({e}). Links follow inline.\n\n{}",
                    table.markdown()
                ));
            }
        };
        let leader = result.standout.as_ref().and_then(|winner| {
            result
                .table
                .iter()
                .position(|row| row.indices == winner.indices)
        });
        let answer = if brief {
            let mut lines = vec![];
            if let Some(i) = leader
                && let Some(top) = &result.standout
            {
                let d = &result.table[i];
                let r = &table.rows[i];
                lines.push(format!(
                    "**Sell {} · {}** · {} · {} asks · {} UTC · {}x the next median",
                    crate::report::escape(&crate::report::label(d)),
                    r.cells[3].text,
                    r.cells[4].text.replace('–', "-"),
                    r.cells[5].text,
                    storage::timestamp(r.observed.unwrap_or(at)),
                    price::display(top.ratio)
                ));
            }
            lines.push(table.summary.clone());
            lines.extend(
                table
                    .notes
                    .iter()
                    .skip(usize::from(leader.is_some()))
                    .cloned(),
            );
            for (i, d) in result.table.iter().enumerate() {
                let row = &table.rows[i];
                let mut line = format!(
                    "{} · {} · {} · {} · {}",
                    d.action.label(),
                    crate::report::escape(&crate::report::label(d)),
                    row.cells[2].text,
                    row.cells[3].text,
                    d.reason
                );
                for warning in &d.warnings {
                    line.push(' ');
                    line.push_str(&crate::report::escape(warning))
                }
                lines.push(line);
            }
            lines.join("\n\n")
        } else {
            for (i, row) in table.rows.iter_mut().enumerate() {
                if leader != Some(i) {
                    for c in &mut row.cells {
                        c.url = None;
                    }
                }
            }
            table.markdown()
        };
        let target = url::Url::from_file_path(path.canonicalize().unwrap_or(path))
            .map_err(|_| anyhow::anyhow!("Unable to represent the report path"))?;
        let title = if opt.no_prices {
            "Full equipment table"
        } else {
            "Full equipment table and Instant Buyout links"
        };
        Ok(format!("{answer}\n\n[{title}]({target})\n"))
    }
}
fn save_report(home: &Path, text: &str) -> Result<PathBuf> {
    let dir = home.join("v1/reports");
    std::fs::create_dir_all(&dir)?;
    let mut f = tempfile::Builder::new()
        .prefix("quick-loot-")
        .suffix(".md")
        .tempfile_in(&dir)?;
    f.write_all(text.as_bytes())?;
    f.as_file().sync_all()?;
    Ok(f.keep()?.1)
}
#[derive(Debug, Args)]
pub struct History {
    pub character: Option<String>,
    #[arg(long)]
    pub league: String,
    #[arg(long)]
    pub query: Option<String>,
    #[arg(long)]
    pub limit: Option<u32>,
    #[arg(long,conflicts_with_all=["limit","query"])]
    pub forget: Option<i64>,
    #[arg(long)]
    pub table: bool,
}
impl History {
    pub fn call(self, home: &Path, desktop: bool, at: i64) -> Result<String> {
        let owner = self.character.unwrap_or_default();
        let db = storage::open(home, self.forget.is_some())?;
        if let Some(id) = self.forget {
            history::forget(&db, &self.league, &owner, id)?;
            return json_text(&json!({"forgotten":id}));
        }
        let history = history::list(
            &db,
            &self.league,
            &owner,
            self.query.as_deref().unwrap_or_default(),
            self.limit.unwrap_or(if desktop { u32::MAX } else { 20 }),
        )?;
        let table = Table::history(&history, at);
        if desktop {
            return json_text(&table.packet()?);
        }
        if self.table {
            return Ok(table.markdown());
        }
        json_text(&history)
    }
}
#[derive(Debug, Args)]
pub struct Compare {
    pub before_id: i64,
    pub after_id: i64,
    #[arg(long)]
    pub league: String,
    #[arg(long, group = "cost")]
    pub spent_ex: Option<i64>,
    #[arg(long, group = "cost")]
    pub forget_spend: bool,
}
impl Compare {
    pub fn call(self, home: &Path, owner: &str, at: i64) -> Result<String> {
        let spending = if self.forget_spend {
            Spending::Forget
        } else {
            self.spent_ex
                .map(Spending::Report)
                .unwrap_or(Spending::Show)
        };
        let mut db = storage::open(home, spending != Spending::Show)?;
        json_text(&history::compare(
            &mut db,
            &self.league,
            owner,
            [self.before_id, self.after_id],
            spending,
            at,
        )?)
    }
}
#[derive(Debug, Args)]
pub struct Rules {
    #[arg(long = "type")]
    pub kind: Option<String>,
    #[arg(long)]
    pub dump_below: Option<f64>,
    #[arg(long)]
    pub keep: Option<f64>,
    #[arg(long,num_args=3,action=clap::ArgAction::Append)]
    pub stat: Vec<String>,
}
impl Rules {
    pub fn call(self, home: &Path) -> Result<String> {
        let edit = self.dump_below.is_some() || self.keep.is_some() || !self.stat.is_empty();
        let mut db = storage::open(home, edit)?;
        let rules = if edit {
            let mut change = score::Edit {
                dump_below: self.dump_below,
                keep: self.keep,
                ..Default::default()
            };
            for v in self.stat.as_chunks::<3>().0 {
                change
                    .stats
                    .insert(v[0].clone(), [v[1].parse()?, v[2].parse()?]);
            }
            storage::edit_rules(
                &mut db,
                self.kind.as_deref().context("Specify --type")?,
                change,
            )?
        } else {
            storage::rules(&db)?
        };
        if let Some(k) = self.kind {
            let mut v = serde_json::to_value(rules.get(&k).context("Unknown item type")?)?;
            v["type"] = k.into();
            return json_text(&v);
        }
        let mut value = serde_json::to_value(rules)?;
        for r in value.as_object_mut().unwrap().values_mut() {
            r.as_object_mut().unwrap().remove("stats");
        }
        json_text(&value)
    }
}
#[derive(Debug, Args)]
pub struct ItemArgs {
    pub file: PathBuf,
    #[arg(long)]
    pub base: Option<String>,
    #[arg(long)]
    pub league: Option<String>,
    #[arg(long)]
    pub variant: Option<String>,
}
impl ItemArgs {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let mut item = Item::parse(&input::read_text(&self.file, 32768)?)?;
        let catalog = crate::catalog::open(home)?;
        crate::craft::base(&mut item, catalog.as_ref(), self.base.as_deref())?;
        if let Some(variant) = self.variant {
            ensure!(
                item.rarity == "Unique" && self.league.is_some() && !variant.is_empty(),
                "Use --variant with a unique item and a league"
            );
            let declared: Vec<_> = item
                .raw
                .lines()
                .filter_map(|s| s.strip_prefix("Variant: "))
                .collect();
            ensure!(
                declared.is_empty()
                    || item.variant.as_ref().map_or_else(
                        || declared.iter().any(|k| k.eq_ignore_ascii_case(&variant)),
                        |k| k.eq_ignore_ascii_case(&variant)
                    ),
                "Variant conflicts with item description"
            );
            item.variant = Some(variant)
        }
        let db = storage::open(home, false)?;
        let mut v = serde_json::to_value(&item)?;
        let rules = storage::rules(&db)?;
        let grade = score::grade(&item, &rules);
        let craft = crate::craft::assess(&item, catalog.as_ref(), &grade, &rules, None)?;
        v["substats"] = json!(grade);
        v["affixes"] = json!(craft.matches);
        v["crafting"] = json!(craft);
        if let Some(name) = self.league {
            trade::league(&name)?;
            v["market"] = if item.rarity == "Unique" {
                json!(price::quote_unique(&db, &name, &item, at)?)
            } else {
                serde_json::Value::Null
            };
            if let Some(salvage) = item.salvage_info() {
                v["salvage"] = json!(salvage);
            }
            if let Some(s) = trade::filters::loot(&name, &item, true)? {
                v["valuation"] = json!({"search":s,"evidence":price::lookup(&db,&name,&item,&s,at)?,"availability_verified":false})
            }
        }
        json_text(&v)
    }
}
#[derive(Debug, Args)]
pub struct Sample {
    #[arg(long)]
    pub league: String,
    #[arg(long, required_unless_present = "exchange")]
    pub key: Option<String>,
    #[arg(long, required_unless_present = "exchange")]
    pub url: Option<String>,
    #[arg(long,conflicts_with_all=["key","url","asks","matches","gold_fee","seen_now","observed_at","broader"])]
    pub exchange: Option<PathBuf>,
    #[arg(long, group = "time")]
    pub observed_at: Option<String>,
    #[arg(long, group = "time")]
    pub seen_now: bool,
    #[arg(long,num_args=1..)]
    pub asks: Vec<String>,
    #[arg(long)]
    pub matches: Option<u32>,
    #[arg(long)]
    pub gold_fee: Option<u32>,
    #[arg(long)]
    pub broader: bool,
}
impl Sample {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        if let Some(file) = self.exchange {
            let count = crate::market::cache::import_overview(
                &mut storage::open(home, true)?,
                &self.league,
                &super::market::read(&file)?,
                at,
            )?;
            return json_text(
                &json!({"league":self.league,"stored":count,"source":"poe.ninja","offline":true,"availability_verified":false}),
            );
        }
        let observed_at = if self.seen_now {
            storage::timestamp(at)
        } else {
            self.observed_at
                .context("Supply --observed-at with time zone or --seen-now")?
        };
        let sample = Observation {
            league: self.league,
            key: self.key.context("Supply a price key")?,
            url: self.url.context("Supply a matching URL")?,
            observed_at,
            broader: self.broader,
            matches: self.matches,
            gold_fee: self.gold_fee,
            asks: self.asks,
        };
        sample.validate(at)?;
        json_text(&price::record(&storage::open(home, true)?, &sample, at)?)
    }
}

#[derive(Debug, Args)]
pub struct Loot {
    #[command(flatten)]
    pub sim: super::characters::Sim,
    #[command(flatten)]
    pub input: Input,
    #[arg(long, default_value = "balanced")]
    pub prefer: Prefer,
    #[arg(long, group = "save")]
    pub record: bool,
    #[arg(long, group = "save")]
    pub private: bool,
    #[arg(long)]
    pub offline: bool,
    #[arg(long)]
    pub no_prices: bool,
    #[arg(long, group = "scope")]
    pub incremental: bool,
    #[arg(long, group = "scope")]
    pub full_history: bool,
    #[arg(long)]
    pub estimates: bool,
}
impl Loot {
    pub fn call(
        self,
        home: &Path,
        reader: &mut dyn HistoryReader,
        at: i64,
        after: &mut Option<crate::market::cache::Daily>,
    ) -> Result<String> {
        let saved = self.sim.who.read(home)?;
        let opt = Options {
            league: Some(saved.league.clone()),
            owner: saved.name.clone(),
            prefer: self.prefer,
            record: self.record,
            private: self.private,
            offline: self.offline,
            no_prices: self.no_prices,
            last: self.input.last,
            incremental: self.incremental,
            full_history: self.full_history,
            ..Default::default()
        };
        let (mut run, meta) = crate::character_loot::Check {
            saved: &saved,
            options: &opt,
            estimates: self.estimates,
            skill: self.sim.skill.as_deref(),
        }
        .run(home, self.input.source(false)?, reader, at)?;
        *after = crate::market::cache::Daily::schedule(home, &opt, &mut run);
        let mut out = run.json()?;
        out.as_object_mut()
            .unwrap()
            .extend(meta.as_object().unwrap().clone());
        out["cache_requested"] = json!(after.is_some());
        json_text(&out)
    }
}
