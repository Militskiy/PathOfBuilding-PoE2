//! Console dispatch is also exercised in-process by the offline benchmark.
mod characters;
mod drops;
mod market;
use crate::catalog;
use crate::{input::WindowsHistory, storage};
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
#[derive(Clone, Debug, ValueEnum)]
pub enum CatalogOperation {
    Refresh,
    Index,
    Status,
}
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Path of Building 2 • Windows assistant. Run without a command for the desktop."
)]
pub struct Cli {
    #[arg(long, global = true)]
    pub home: Option<PathBuf>,
    #[arg(long, global = true)]
    pub desktop: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Check local storage without opening an account or calculator.
    Doctor,
    Init,
    /// Update the public game catalog or index a local seven-file RePoE snapshot.
    Catalog {
        operation: CatalogOperation,
        path: Option<PathBuf>,
    },
    Lookup {
        kind: String,
        query: String,
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
    Affixes {
        base: String,
        #[arg(long)]
        level: Option<u32>,
        #[arg(long, default_value = "")]
        filter: String,
    },
    DesktopInfo,
    /// Saved summaries in a single league or across all leagues.
    #[command(visible_aliases=["character-list","builds"])]
    Characters(characters::Characters),
    AccountSession(characters::Session),
    CharacterSync(characters::Sync),
    Sync(characters::FileBuild),
    BuildSync(characters::BuildSync),
    Simulate(characters::Sim),
    GearCheck(characters::Check),
    /// Check English copies once, with no calculator or login.
    QuickLoot(drops::Quick),
    /// Brief Quick Loot. Defaults to one history read and local recording.
    Ql(drops::Quick),
    Item(drops::ItemArgs),
    LootRules(drops::Rules),
    LootHistory(drops::History),
    QuickCompare(drops::Compare),
    LootCompare {
        character: String,
        #[command(flatten)]
        options: drops::Compare,
    },
    LootPrices(drops::Sample),
    #[command(flatten)]
    Market(market::Command),
    /// Open a verified Instant Buyout share in the system browser.
    MarketOpen {
        #[arg(long)]
        league: String,
        #[arg(long)]
        url: String,
    },
}
pub fn json_text(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}
impl Cli {
    pub fn execute(self) -> Result<String> {
        self.dispatch(&mut None)
    }
    pub fn dispatch(self, after: &mut Option<crate::market::cache::Daily>) -> Result<String> {
        *after = None;
        let home = match self.home {
            Some(path) => path,
            None => storage::default_home()?,
        };
        let at = storage::now();
        let Some(command) = self.command else {
            return crate::desktop::launch(home).map(|_| String::new());
        };
        match command {
            Command::Doctor | Command::Init | Command::DesktopInfo => {
                let db = storage::open(&home, matches!(command, Command::Init))?;
                let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
                let healthy: String = db.pragma_query_value(None, "quick_check", |r| r.get(0))?;
                json_text(
                    &json!({"version":env!("CARGO_PKG_VERSION"),"schema":version,"database":healthy,"leagues":storage::leagues(&db)?,
                    "pages":crate::desktop::Page::ALL.map(|p|p.title()),"quick_loot":"offline","engine":{"runtime":true,"started":false}}),
                )
            }
            Command::Catalog { operation, path } => json_text(&match (operation, path) {
                (CatalogOperation::Refresh, None) => catalog::download(&home)?,
                (CatalogOperation::Status, None) => catalog::open(&home)?
                    .as_ref()
                    .map(catalog::summary)
                    .transpose()?
                    .unwrap_or(json!({})),
                (CatalogOperation::Index, Some(path)) => catalog::index(&home, &path)?,
                _ => anyhow::bail!("Supply a catalog directory only for catalog index"),
            }),
            Command::Lookup { kind, query, limit } => json_text(&catalog::lookup(
                &catalog::require(&home)?,
                &kind,
                &query,
                limit,
            )?),
            Command::Affixes {
                base,
                level,
                filter,
            } => {
                let mut entries = catalog::pool(&catalog::require(&home)?, &base, level)?;
                let text = filter.to_lowercase();
                entries.retain(|a| {
                    [&a.id, &a.effect, &a.family, &a.kind]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&text))
                });
                json_text(&entries)
            }
            Command::Characters(args) => args.call(&home),
            Command::AccountSession(args) => args.call(&home),
            Command::CharacterSync(args) => args.call(&home, at),
            Command::Sync(args) => args.call(&home, at),
            Command::BuildSync(args) => args.call(&home, at),
            Command::Simulate(args) => args.call(&home),
            Command::GearCheck(args) => args.call(&home, at),
            Command::QuickLoot(args) => {
                args.call(&home, &mut WindowsHistory, self.desktop, false, at, after)
            }
            Command::Ql(args) => {
                args.call(&home, &mut WindowsHistory, self.desktop, true, at, after)
            }
            Command::LootHistory(args) => args.call(&home, self.desktop, at),
            Command::LootPrices(args) => args.call(&home, at),
            Command::Item(args) => args.call(&home, at),
            Command::LootRules(args) => args.call(&home),
            Command::QuickCompare(args) => args.call(&home, "", at),
            Command::LootCompare { character, options } => options.call(&home, &character, at),
            Command::Market(command) => command.call(&home, self.desktop, at),
            Command::MarketOpen { league, url } => {
                crate::trade::open(&url, &league)?;
                json_text(&json!({"opened":true,"availability_verified":false}))
            }
        }
    }
}
