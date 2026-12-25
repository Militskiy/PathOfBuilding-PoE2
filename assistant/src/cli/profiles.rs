use super::{characters::Who, json_text};
use crate::{
    input, profiles,
    purchases::{self, Select},
    runes,
    snapshots::{self, Snapshot, edits},
    storage,
};
use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Args)]
pub struct Target {
    #[command(flatten)]
    pub who: Who,
    /// Retained for compatibility. Only explicitly synchronized snapshots are read.
    #[arg(long)]
    pub cached: bool,
}
impl Target {
    pub fn read(&self, db: &Connection) -> Result<Snapshot> {
        snapshots::require(db, &self.who.league, &self.who.character)
    }
}
pub fn read_json<T: DeserializeOwned>(file: &Path) -> Result<T> {
    serde_json::from_str(&input::read_text(file, 8_000_000)?).context("Invalid JSON file")
}
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Rank equipped slots and probe one hypothetical stat at a time.
    Analyze {
        #[command(flatten)]
        target: Target,
        #[arg(long,num_args=1..)]
        slots: Vec<String>,
        #[arg(long)]
        skill: Option<String>,
        #[arg(long)]
        estimates: bool,
        #[arg(long, allow_hyphen_values = true)]
        resistance_reference: Option<f64>,
    },
    /// Start a manual record without inferring gear from partial names.
    Start {
        #[command(flatten)]
        who: Who,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    Show {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        raw: bool,
    },
    History(Target),
    Profile {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    Level {
        #[command(flatten)]
        target: Target,
        #[arg(required_unless_present = "use_import")]
        level: Option<u32>,
        #[arg(long, conflicts_with = "level")]
        use_import: bool,
    },
    Equip(Equip),
    Rune {
        #[command(flatten)]
        target: Target,
        slot: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        socket: Option<usize>,
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        add_socket: bool,
    },
    Purchases {
        #[command(flatten)]
        target: Target,
        #[arg(long, conflicts_with = "unavailable")]
        available: Option<i64>,
        #[arg(long)]
        unavailable: Option<i64>,
    },
}
#[derive(Debug, Args)]
#[command(group=clap::ArgGroup::new("source").args(["file","loot_id","loot_name","purchase_id","empty","use_import"]).required(true))]
pub struct Equip {
    #[command(flatten)]
    target: Target,
    slot: Option<String>,
    #[arg(long)]
    file: Option<PathBuf>,
    #[arg(long)]
    loot_id: Option<i64>,
    #[arg(long)]
    purchase_id: Option<i64>,
    #[arg(long)]
    loot_name: Option<String>,
    #[arg(long)]
    empty: bool,
    #[arg(long)]
    use_import: bool,
}
impl Command {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let mut db = storage::open(
            home,
            match &self {
                Self::Show { .. } | Self::History(_) | Self::Analyze { .. } => false,
                Self::Profile { file, .. } => file.is_some(),
                Self::Purchases {
                    available,
                    unavailable,
                    ..
                } => available.is_some() || unavailable.is_some(),
                _ => true,
            },
        )?;
        match self {
            Self::Start { who, file } => {
                let notes = file
                    .as_deref()
                    .map(read_json)
                    .transpose()?
                    .unwrap_or_else(|| json!({}));
                let saved = profiles::start(&mut db, &who.league, &who.character, &notes, at)?;
                json_text(&profiles::result(&saved)?)
            }
            Self::Analyze {
                target,
                slots,
                skill,
                estimates,
                resistance_reference,
            } => {
                let s = target.read(&db)?;
                let book = runes::Book::open(home)?;
                let options = crate::analysis::Options {
                    slots,
                    skill,
                    resistance_reference,
                };
                let local = || crate::analysis::inspect(&db, &s, &book, &options, None, at);
                let result = if estimates
                    || !s.conflicts.is_empty()
                    || s.body.origin == snapshots::Origin::Manual
                {
                    local()?
                } else {
                    match crate::engine::Runtime::default().run(home, |w| {
                        crate::analysis::inspect(&db, &s, &book, &options, Some(w), at)
                    }) {
                        Ok(result) => result,
                        Err(err) if err.is::<crate::engine::Unavailable>() => {
                            let mut result = local()?;
                            result["warnings"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!(err.to_string()));
                            result
                        }
                        Err(e) => return Err(e),
                    }
                };
                json_text(&result)
            }
            Self::Show { target, raw } => {
                json_text(&profiles::show(&db, &target.read(&db)?, raw, at)?)
            }
            Self::History(target) => json_text(&edits::history(&db, &target.read(&db)?)?),
            Self::Profile { target, file } => {
                let s = target.read(&db)?;
                if let Some(path) = file {
                    profiles::replace(&mut db, &s, &read_json(&path)?, at)?;
                }
                json_text(&profiles::profile(&db, &s)?)
            }
            Self::Level { target, level, .. } => {
                let s = target.read(&db)?;
                json_text(&profiles::result(&edits::level(&mut db, &s, level, at)?)?)
            }
            Self::Equip(args) => {
                let s = args.target.read(&db)?;
                let text = args
                    .file
                    .as_deref()
                    .map(|p| input::read_text(p, 32768))
                    .transpose()?;
                let pick = if let Some(raw) = text.as_deref() {
                    Select::Manual(raw)
                } else if let Some(id) = args.loot_id {
                    Select::Loot(id)
                } else if let Some(name) = args.loot_name {
                    Select::Loot(purchases::loot_id(&db, &s, &name)?)
                } else if let Some(id) = args.purchase_id {
                    Select::Purchase(id)
                } else if args.empty {
                    Select::Empty
                } else {
                    Select::Import
                };
                json_text(&purchases::equip(
                    &mut db,
                    &s,
                    args.slot.as_deref(),
                    pick,
                    at,
                )?)
            }
            Self::Rune {
                target,
                slot,
                name,
                socket,
                replace,
                add_socket,
            } => {
                let s = target.read(&db)?;
                let change = runes::Change {
                    name: &name,
                    socket,
                    replace,
                    add_socket,
                };
                json_text(&purchases::rune(
                    &mut db,
                    &s,
                    &slot,
                    change,
                    &runes::Book::open(home)?,
                    at,
                )?)
            }
            Self::Purchases {
                target,
                available,
                unavailable,
            } => {
                let s = target.read(&db)?;
                let update = available
                    .map(|id| (id, true))
                    .or_else(|| unavailable.map(|id| (id, false)));
                json_text(&purchases::ledger(&mut db, &s, update, at)?)
            }
        }
    }
}
