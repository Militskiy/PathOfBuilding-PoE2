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
                    ..Default::default()
                },
                resources: if self.example_prices {
                    p::Resources::boots_example(&self.league)
                } else {
                    Default::default()
                },
            }
        };
        ensure!(!self.league.trim().is_empty(), "Choose a league");
        let report = p::analyze(home, &self.league, &item, &request, &p::Cancel::default())?;
        if self.format == "markdown" {
            Ok(report.markdown())
        } else {
            super::json_text(&report)
        }
    }
}
