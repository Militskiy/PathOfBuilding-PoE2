use super::json_text;
use crate::{
    input::{Batch, HistoryReader},
    stash::{self, vision},
    storage,
};
use anyhow::{Result, ensure};
use clap::{Args, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Stage an explicit import, inspect it and accept selected rows.
    Stash {
        #[command(subcommand)]
        operation: Operation,
    },
    /// Correct a single tab or inspect absolute balances. A purchase never edits them.
    Currency {
        #[arg(long)]
        league: String,
        #[arg(long)]
        tab: Option<String>,
        #[arg(long,num_args=1..,value_name="CODE=COUNT")]
        set: Vec<String>,
        #[arg(long)]
        history: bool,
    },
}
#[derive(Debug, Subcommand)]
pub enum Operation {
    Import(Import),
    List {
        #[arg(long)]
        league: String,
        #[arg(long)]
        tab: Option<String>,
        #[arg(long, default_value = "")]
        query: String,
        #[arg(long)]
        scores: bool,
        #[arg(long)]
        raw: bool,
    },
    Review {
        #[arg(long)]
        league: String,
        #[arg(long)]
        batch: i64,
        #[arg(long)]
        raw: bool,
    },
    Accept {
        #[arg(long)]
        league: String,
        #[arg(long)]
        batch: i64,
        #[arg(long,num_args=1..)]
        only: Option<Vec<usize>>,
    },
    Discard {
        #[arg(long)]
        league: String,
        #[arg(long)]
        batch: i64,
    },
    Remove {
        #[arg(long)]
        league: String,
        #[arg(long)]
        id: i64,
    },
}
#[derive(Debug, Args)]
#[command(group=clap::ArgGroup::new("source").args(["file","history","image"]).required(true))]
pub struct Import {
    #[arg(long)]
    league: String,
    #[arg(long)]
    tab: String,
    #[arg(long)]
    file: Option<PathBuf>,
    #[arg(long, visible_alias = "clipboard-history")]
    history: bool,
    #[arg(long)]
    image: Option<PathBuf>,
    #[arg(long,default_value="auto",value_parser=["auto","currency","runes","essences","text"])]
    layout: String,
    #[arg(long, num_args = 4, requires = "image")]
    crop: Option<Vec<u32>>,
}
impl Import {
    fn run(self, home: &Path, at: i64, reader: &mut impl HistoryReader) -> Result<String> {
        stash::check_tab(&self.league, &self.tab)?;
        ensure!(
            self.image.is_some() || self.layout == "auto",
            "--layout requires --image"
        );
        let (source, batch, info) = if let Some(path) = self.image {
            let (batch, info) = vision::scan(home, &path, &self.layout, self.crop.as_deref())?;
            ("image", batch, info)
        } else if let Some(path) = self.file {
            ("file", Batch::file(&path)?, Default::default())
        } else {
            ensure!(self.history, "Choose a stash input");
            ("history", reader.read_once()?, Default::default())
        };
        let mut db = storage::open(home, !batch.entries.is_empty())?;
        json_text(
            &stash::stage(&mut db, &self.league, &self.tab, source, batch, info, at)?.packet(false),
        )
    }
}
impl Command {
    pub fn call(self, home: &Path, at: i64, reader: &mut impl HistoryReader) -> Result<String> {
        let open = |write| storage::open(home, write);
        match self {
            Self::Currency {
                league,
                tab,
                set,
                history,
            } => {
                let counts = stash::counts(&set)?;
                stash::check_tab(&league, tab.as_deref().unwrap_or("Currency"))?;
                let mut db = open(!counts.is_empty())?;
                let changes = if counts.is_empty() {
                    Default::default()
                } else {
                    stash::correct(
                        &mut db,
                        &league,
                        tab.as_deref().unwrap_or("Currency"),
                        &counts,
                        at,
                    )?
                };
                let mut wallet = stash::wallet(&db, &league, tab.as_deref(), history)?;
                wallet.changes = changes;
                json_text(&wallet)
            }
            Self::Stash { operation } => match operation {
                Operation::Import(args) => args.run(home, at, reader),
                Operation::List {
                    league,
                    tab,
                    query,
                    raw,
                    scores,
                } => json_text(&stash::list(
                    &open(false)?,
                    &league,
                    tab.as_deref(),
                    &query,
                    stash::Details {
                        raw,
                        scores,
                        at,
                        catalog: if scores {
                            crate::catalog::open(home)?
                        } else {
                            None
                        }
                        .as_ref(),
                    },
                )?),
                Operation::Review { league, batch, raw } => {
                    json_text(&stash::review(&open(false)?, &league, batch)?.packet(raw))
                }
                Operation::Accept {
                    league,
                    batch,
                    only,
                } => json_text(&stash::accept(
                    &mut open(true)?,
                    &league,
                    batch,
                    only.as_deref(),
                    at,
                )?),
                Operation::Discard { league, batch } => {
                    json_text(&stash::discard(&open(true)?, &league, batch)?)
                }
                Operation::Remove { league, id } => {
                    json_text(&stash::remove(&open(true)?, &league, id)?)
                }
            },
        }
    }
}
