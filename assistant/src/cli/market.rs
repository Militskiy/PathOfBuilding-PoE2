use super::json_text;
use crate::{
    catalog,
    market::{
        browse::{self, BaseFilter},
        cache, exchange, scout, unique,
    },
    report::{Selection, Table},
    storage,
};
use anyhow::{Result, bail, ensure};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand)]
pub enum Command {
    MarketStatus {
        #[arg(long)]
        league: String,
        #[arg(long)]
        table: bool,
    },
    /// Fetch supported public feeds, or import an explicitly dated local snapshot.
    MarketRefresh {
        #[arg(long)]
        league: String,
        #[arg(long)]
        table: bool,
        #[arg(long, conflicts_with = "snapshot")]
        if_due: bool,
        #[arg(long)]
        snapshot: Option<PathBuf>,
    },
    MarketUniques(View),
    MarketExchange(View),
    MarketBases {
        #[command(flatten)]
        view: View,
        #[arg(long)]
        level: Option<u32>,
        #[arg(long, default_value_t = 0)]
        quality: u32,
        #[arg(long, default_value_t = 0)]
        sockets: u32,
    },
    /// Enter both Ex paid and Ex received per unit, or reset to an automatic rate.
    MarketQuote {
        #[arg(long)]
        league: String,
        #[arg(long)]
        code: String,
        #[arg(long)]
        buy: Option<String>,
        #[arg(long)]
        sell: Option<String>,
        #[arg(long)]
        automatic: bool,
    },
    UniquePrices {
        #[arg(long)]
        league: String,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long, default_value = "")]
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Rates {
        digest: PathBuf,
        #[arg(long)]
        league: String,
        #[arg(long, default_value = "ex")]
        unit: String,
    },
    RatesRefresh {
        #[arg(long)]
        league: String,
        #[arg(long, default_value = "ex")]
        unit: String,
        #[arg(long)]
        offline: bool,
    },
}
#[derive(Clone, Debug, ValueEnum)]
pub enum Sort {
    Name,
    Price,
    PriceAsc,
}
#[derive(Debug, Args)]
pub struct View {
    #[arg(long)]
    league: String,
    #[arg(long)]
    table: bool,
    #[arg(long, default_value = "")]
    query: String,
    #[arg(long)]
    limit: Option<usize>,
    #[arg(long, default_value_t = 0)]
    offset: usize,
    #[arg(long, value_enum, default_value = "name")]
    sort: Sort,
}
impl View {
    fn present(
        &self,
        mut table: Table,
        desktop: bool,
        status: Option<cache::Status>,
    ) -> Result<String> {
        ensure!(
            self.limit.is_none_or(|n| (1..=5000).contains(&n)),
            "Choose a limit from 1 to 5000"
        );
        let limit = self.limit.unwrap_or(if desktop { usize::MAX } else { 50 });
        let column = table.default_sort.map_or(0, |(i, _)| i);
        let sort = match self.sort {
            Sort::Name => (0, false),
            Sort::Price => (column, true),
            Sort::PriceAsc => (column, false),
        };
        let mut order = Selection {
            query: self.query.clone(),
            sort: Some(sort),
            ..Default::default()
        }
        .order(&table);
        let total = order.len();
        if matches!(self.sort, Sort::Name) && !self.query.is_empty() {
            order.sort_by_key(|&i| {
                let row = &table.rows[i];
                !(row.cells[0].text.eq_ignore_ascii_case(&self.query)
                    || row.id.eq_ignore_ascii_case(&self.query))
            })
        }
        let mut rows = std::mem::take(&mut table.rows);
        table.rows = order
            .into_iter()
            .skip(self.offset)
            .take(limit)
            .map(|i| std::mem::take(&mut rows[i]))
            .collect();
        if self.limit.is_some() || self.offset != 0 || !self.query.is_empty() {
            table.retain_observations();
        }
        if self.table {
            return Ok(table.markdown());
        }
        let mut packet = if desktop {
            table.packet()?
        } else {
            let items = table
                .rows
                .iter()
                .map(browse::value)
                .collect::<Result<Vec<_>>>()?;
            json!({"league":self.league,"items":items,"count":items.len(),"offline":true})
        };
        packet["offset"] = json!(self.offset);
        packet["total"] = json!(total);
        if let Some(state) = status {
            packet["exchange_count"] = json!(state.exchange_count);
            packet["exchange_priced"] = json!(state.exchange_priced);
            packet["exchange_hour"] = json!(state.exchange_hour);
            packet["exchange_errors"] = json!(state.exchange_errors);
            packet["exchange_categories"] = json!(state.exchange_categories);
            packet["cache"] = json!(state);
        }
        json_text(&packet)
    }
}
pub(super) use crate::market::read;
fn state(status: cache::Status, table: bool, desktop: bool) -> Result<String> {
    if table {
        return Ok(browse::coverage(&status).markdown());
    }
    if desktop {
        let mut packet = browse::coverage(&status).packet()?;
        packet["cache"] = json!(status);
        return json_text(&packet);
    }
    json_text(&status)
}
impl Command {
    pub fn call(self, home: &Path, desktop: bool, at: i64) -> Result<String> {
        let db = || storage::open(home, false);
        match self {
            Self::MarketStatus { league, table } => state(
                cache::status(&db()?, &league, catalog::open(home)?.as_ref(), at)?,
                table,
                desktop,
            ),
            Self::MarketRefresh {
                league,
                table,
                if_due,
                snapshot,
            } => {
                let status = if let Some(path) = snapshot {
                    cache::import(
                        &mut storage::open(home, true)?,
                        catalog::open(home)?.as_ref(),
                        &league,
                        &read(&path)?,
                        at,
                    )?
                } else {
                    cache::refresh(home, &league, if_due, at)?
                };
                state(status, table, desktop)
            }
            Self::MarketUniques(view) => view.present(
                browse::uniques(&db()?, &view.league, catalog::open(home)?.as_ref(), at)?,
                desktop,
                None,
            ),
            Self::MarketBases {
                view,
                level,
                quality,
                sockets,
            } => view.present(
                browse::bases(
                    &db()?,
                    &view.league,
                    catalog::open(home)?.as_ref(),
                    BaseFilter {
                        level,
                        quality,
                        sockets,
                    },
                    at,
                )?,
                desktop,
                None,
            ),
            Self::MarketExchange(view) => {
                let cat = catalog::open(home)?;
                let db = db()?;
                let state = cache::status(&db, &view.league, cat.as_ref(), at)?;
                view.present(
                    browse::currencies(&db, &view.league, cat.as_ref(), at)?,
                    desktop,
                    Some(state),
                )
            }
            Self::MarketQuote {
                league,
                code,
                buy,
                sell,
                automatic,
            } => {
                let prices = match (automatic, buy.as_deref(), sell.as_deref()) {
                    (true, None, None) => None,
                    (false, Some(a), Some(b)) => Some((a, b)),
                    _ => bail!("Supply --buy and --sell in Ex per unit, or --automatic"),
                };
                let names = exchange::names(catalog::open(home)?.as_ref())?;
                json_text(&exchange::quote(
                    &mut storage::open(home, true)?,
                    &league,
                    &code,
                    &names,
                    prices,
                    at,
                )?)
            }
            Self::UniquePrices {
                league,
                file,
                query,
                limit,
            } => {
                ensure!(
                    (1..=5000).contains(&limit),
                    "Choose a positive limit up to 5000"
                );
                let mut db = storage::open(home, file.is_some())?;
                let stored = if let Some(path) = file {
                    unique::import(&mut db, &league, &read(&path)?, at)?
                } else {
                    0
                };
                let mut rows = unique::read(&db, &league, &query, at)?;
                rows.truncate(limit);
                json_text(
                    &json!({"league":league,"stored":stored,"count":rows.len(),"observations":rows,"offline":true,
                    "stale":rows.iter().filter(|r|r.stale).count()}),
                )
            }
            Self::Rates {
                league,
                digest,
                unit,
            } => json_text(&exchange::direct_rates(
                &league,
                &read(&digest)?,
                &unit,
                at,
            )?),
            Self::RatesRefresh {
                league,
                unit,
                offline,
            } => json_text(&scout::refresh(home, &league, &unit, offline, at)?),
        }
    }
}
