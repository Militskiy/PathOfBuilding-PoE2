use super::json_text;
use crate::{
    engine::{update::Installation, worker::Worker},
    release::{self, Kind},
};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};

#[derive(Debug, Subcommand)]
pub enum Updates {
    /// Check the installed pair without starting a calculator.
    Status,
    /// Check local media or the configured release directory.
    Check {
        #[arg(long)]
        source: Option<PathBuf>,
    },
    /// Recheck the signed inventory and install the exact proposal.
    Install {
        #[arg(long)]
        source: Option<PathBuf>,
        #[arg(long)]
        expected: String,
    },
    /// Verify the signed inventory, calculator, import and swap.
    Verify,
    /// Select the previous verified application and its engine.
    Restore {
        #[arg(long)]
        expected: String,
    },
    /// Restore the originally extracted program and its engine selection.
    Recover,
}
impl Updates {
    pub fn call(self, home: &Path) -> Result<String> {
        match self {
            Self::Status => json_text(&release::status(home)?),
            Self::Check { source } => json_text(&release::check(home, source.as_deref())?),
            Self::Install { source, expected } => {
                json_text(&release::install(home, source.as_deref(), &expected)?)
            }
            Self::Verify => json_text(&release::verify(home)?),
            Self::Restore { expected } => json_text(&release::restore(home, Some(&expected))?),
            Self::Recover => json_text(&release::restore(home, None)?),
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Action {
    Status,
    Check,
    Bundled,
    VerifyBundle,
    Update,
    Rollback,
    Test,
    Verify,
    Install,
    Recover,
}
#[derive(Debug, Args)]
pub struct Engine {
    operation: Action,
    /// Optional positional data directory for compatibility with the first native host.
    directory: Option<PathBuf>,
    /// Signed standalone .pack for "engine install HOME FILE".
    file: Option<PathBuf>,
    /// Signed release directory or pack.
    #[arg(long)]
    source: Option<PathBuf>,
    #[arg(long)]
    version: Option<String>,
    #[arg(long)]
    commit: Option<String>,
    /// Receipt from engine check. Pins the complete pack and current installation.
    #[arg(long)]
    expected: Option<String>,
}
impl Engine {
    pub fn call(self, home: Option<PathBuf>) -> Result<String> {
        use Action::*;
        ensure!(
            self.directory.is_none() || home.is_none(),
            "Supply the home once"
        );
        let home = match home.or(self.directory) {
            Some(path) => path,
            None => crate::storage::default_home()?,
        };
        let install = Installation::new(&home)?;
        ensure!(
            matches!(self.operation, Install) || self.file.is_none(),
            "Only install accepts a positional pack"
        );
        ensure!(
            matches!(self.operation, Update | Install | Check) || self.source.is_none(),
            "Choose check, update or install for a source"
        );
        ensure!(
            matches!(self.operation, Update)
                || (self.version.is_none() && self.commit.is_none() && self.expected.is_none()),
            "Version, commit and receipt apply to engine update"
        );
        let _slot = if matches!(self.operation, Install | Recover | Rollback | Bundled) {
            release::guard_engine_switch()?
        } else {
            None
        };
        match self.operation {
            Status => json_text(&install.selection()?),
            Check => json_text(&release::check(&home, self.source.as_deref())?),
            VerifyBundle => json_text(&Worker::spawn(&install.baseline)?.validate()?),
            Test | Verify => json_text(&install.open()?.validate()?),
            Recover | Bundled => json_text(&install.recover_baseline()?),
            Install => {
                ensure!(
                    self.source.is_none() || self.file.is_none(),
                    "Choose one calculator pack"
                );
                json_text(
                    &install.install(
                        &self
                            .source
                            .or(self.file)
                            .context("Supply a signed calculator pack")?,
                        None,
                    )?,
                )
            }
            Rollback => json_text(&install.rollback()?),
            Update => {
                let check = release::check(&home, self.source.as_deref())?;
                let p = check.proposal.context(check.message)?;
                ensure!(
                    p.kind == Kind::Engine,
                    "Use updates install for an application release"
                );
                if let Some(expected) = &self.expected {
                    ensure!(
                        expected == &p.receipt,
                        "The proposal has changed. Check for updates again."
                    );
                }
                if self.expected.is_none() || self.version.is_some() || self.commit.is_some() {
                    ensure!(
                        self.version.as_ref() == Some(&p.engine.version)
                            && self.commit.as_ref() == Some(&p.engine.source),
                        "Supply --expected from engine check or the exact --version and --commit"
                    );
                }
                json_text(&release::install(
                    &home,
                    self.source.as_deref(),
                    &p.receipt,
                )?)
            }
        }
    }
}
