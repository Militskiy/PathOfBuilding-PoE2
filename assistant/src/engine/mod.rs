//! Each worker owns exactly one immutable, authenticated engine revision.
pub mod audit;
pub mod update;
mod vm;
pub mod worker;

use crate::pack::{LoadTime, Revision};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEMO: &str = include_str!("../../fixtures/demo.pobxml");
pub const MAX_FRAME: usize = 24 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub revision: Revision,
    pub digest: String,
    pub runtime: String,
    pub times: LoadTime,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    #[serde(default)]
    pub provenance: Option<Provenance>,
    pub skill: String,
    #[serde(default)]
    pub skill_id: String,
    pub weapon_set: u32,
    pub level: u32,
    pub class: Option<String>,
    pub tree: Option<String>,
    #[serde(default)]
    pub slots: BTreeMap<String, String>,
    #[serde(default)]
    pub active_slots: BTreeMap<String, String>,
    #[serde(default)]
    pub item_levels: BTreeMap<String, u32>,
    pub mechanic_warning: Option<String>,
    pub skill_disabled: Option<String>,
    #[serde(flatten)]
    pub values: BTreeMap<String, f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    pub source: String,
    pub engine_hash: String,
    pub bridge: u32,
    pub build_revision: String,
}
impl Stats {
    pub fn equivalent(&self, other: &Self) -> bool {
        let mut a = self.clone();
        let mut b = other.clone();
        a.provenance = None;
        b.provenance = None;
        a == b
    }

    pub fn stat(&self, key: &str) -> Option<f64> {
        self.values.get(key).copied()
    }
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    Evaluate(Vec<String>),
    Import {
        previous: String,
        character: serde_json::Value,
    },
    RoundTrip(String),
}

#[derive(Serialize, Deserialize)]
pub enum Response {
    Ready(Box<Info>),
    Stats(Vec<Stats>),
    Build(String),
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Validation {
    pub life: Vec<Option<f64>>,
    pub skill: String,
    pub dps: Option<f64>,
    pub other: String,
    pub first_batch_ms: f64,
    pub validate_reload_ms: f64,
}
