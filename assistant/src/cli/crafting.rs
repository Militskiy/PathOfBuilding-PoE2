//! Local crafting planner. The existing craft command remains a single-add comparison.
use crate::{craft::planner as p, input};
use anyhow::{Result, ensure};
use clap::Args;
use std::path::{Path, PathBuf};

#[derive(Args, Debug)]
pub struct PlanCraft {
    #[arg(long)]
    pub league: String,
    /// One version 1 item or supported GGG Item object.
    #[arg(long, required_unless_present = "example", conflicts_with = "example")]
    pub item: Option<PathBuf>,
    #[arg(long,value_parser=["normal","boots","rare","sword73","sword82","one-exalt"])]
    pub example: Option<String>,
    /// Optional JSON request with goals and choices.
    #[arg(long)]
    pub request: Option<PathBuf>,
    /// Use the illustrative 3/12/1/2 Ex boots table instead of cached quotes.
    #[arg(long, conflicts_with = "request")]
    pub example_prices: bool,
    /// Opt in to conditional random instructions after the proof check.
    #[arg(long, conflicts_with = "request")]
    pub risk: bool,
    /// Rehearse 10,000 paths with the chosen material policy.
    #[arg(long, requires = "risk", conflicts_with = "request")]
    pub rehearse: bool,
    #[arg(long, requires = "rehearse")]
    pub seed: Option<u32>,
    #[arg(long, requires = "rehearse")]
    pub limit: Option<u16>,
    #[arg(long, requires = "rehearse")]
    pub five: bool,
    #[arg(long, value_enum, conflicts_with = "request")]
    pub grade: Option<p::Grade>,
    /// Use the supplied Conquerors of Wraeclast snapshot from 25 Dec 2026.
    #[arg(long,conflicts_with_all=["request","example_prices"])]
    pub snapshot_prices: bool,
    #[arg(long, conflicts_with = "request")]
    pub base_price: Option<f64>,
    /// Optional opportunity value in ex, separate from additional spending.
    #[arg(long, conflicts_with = "request")]
    pub starting_ex: Option<f64>,
    #[arg(long, conflicts_with = "request")]
    pub budget_ex: Option<f64>,
    /// Family ID or example alias to check in one Exalted Orb.
    #[arg(long, conflicts_with = "request")]
    pub family: Option<String>,
    #[arg(long, conflicts_with = "request")]
    pub tier: Option<u32>,
    #[arg(long, value_enum, conflicts_with = "request")]
    pub side: Option<crate::craft::Side>,
    /// Set explicit Life and 34% total Fire Resistance as the required goals.
    #[arg(long,conflicts_with_all=["request","preset"])]
    pub life: Option<u32>,
    /// Optional explicit target preset for custom JSON.
    #[arg(long,conflicts_with="request",value_parser=["boots","sword","one-exalt"])]
    pub preset: Option<String>,
    #[arg(long,default_value="json",value_parser=["json","markdown"])]
    pub format: String,
    /// Optional local build. Compare on disposable PoB2 copies only.
    #[arg(long)]
    pub compare_saved: Option<String>,
    /// One-based observed branch in the verified plan.
    #[arg(long, requires = "compare_saved")]
    pub branch: Option<usize>,
}
impl PlanCraft {
    pub fn call(self, home: &Path) -> Result<String> {
        let raw = if let Some(path) = self.item {
            input::read_text(&path, 65_536)?
        } else {
            p::example(self.example.as_deref().unwrap_or("boots")).into()
        };
        let item = p::read_item(&raw)?;
        let request = if let Some(path) = self.request {
            serde_json::from_value::<p::Request>(p::guard_json(&input::read_text(&path, 65_536)?)?)?
        } else {
            let goals = match self.preset.as_deref().or(self.example.as_deref()) {
                Some("sword") => p::Goals::sword(),
                Some(which) => p::Goals::for_example(which),
                None => p::Goals::default(),
            };
            p::Request {
                goals: self.life.map_or(goals, p::Goals::boots),
                exalt: p::ExaltInput {
                    family: self.family,
                    tier: self.tier,
                    side: self.side,
                    ..Default::default()
                },
                strategy: p::Strategy {
                    risk: self.risk,
                    grade: self.grade.unwrap_or_default(),
                    ..Default::default()
                },
                resources: {
                    let mut r = if self.example_prices {
                        p::Resources::boots_example(&self.league)
                    } else {
                        p::Resources::default()
                    };
                    r.archive = self.snapshot_prices;
                    r.cap = self.budget_ex;
                    if let Some(value) = self.starting_ex {
                        r.league = Some(self.league.clone());
                        r.starting_ex = Some(value);
                    }
                    if let Some(cost) = self.base_price {
                        r.league = Some(self.league.clone());
                        r.quotes.insert(p::REPLACEMENT.into(), cost);
                    }
                    r
                },
                rehearsal: self.rehearse.then(|| {
                    let config = p::Settings::default();
                    p::Settings {
                        seed: self.seed.unwrap_or(config.seed),
                        limit: self.limit.unwrap_or(config.limit),
                        five: self.five,
                        ..config
                    }
                }),
            }
        };
        ensure!(!self.league.trim().is_empty(), "Choose a league");
        let cancel = p::Cancel::default();
        let mut report = p::analyze(home, &self.league, &item, &request, &cancel)?;
        if let Some(name) = self.compare_saved {
            let branch = self.branch.unwrap_or(1);
            ensure!(branch > 0, "Branch numbers start at 1");
            let saved = crate::snapshots::require(
                &crate::storage::open(home, false)?,
                &self.league,
                &name,
            )?;
            let runtime = crate::engine::Runtime::default();
            report.comparison = Some(report.compare_saved(
                home,
                &runtime,
                &saved.summary()?,
                branch - 1,
                &cancel,
            )?);
        }
        if self.format == "markdown" {
            Ok(report.markdown())
        } else {
            super::json_text(&report)
        }
    }
}
