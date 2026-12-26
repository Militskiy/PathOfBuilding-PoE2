//! Each worker owns exactly one immutable, authenticated engine revision.
pub mod audit;
pub mod progression;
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub passive_names: BTreeMap<String, String>,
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
    Inspect(Vec<String>),
    Progress {
        xmls: Vec<String>,
        discovery: Option<progression::Discovery>,
    },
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
    Progress(Vec<progression::Reading>),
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

/// A desktop session starts its calculator on the first calculation request. Jobs
/// share one warm process per selected pack. A failed operation evicts it.
#[derive(Clone, Default)]
pub struct Runtime(std::sync::Arc<std::sync::Mutex<Option<Running>>>);
struct Running {
    directory: std::path::PathBuf,
    active: String,
    process: worker::Worker,
}
#[derive(Debug)]
pub struct Unavailable(String);
impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Calculator unavailable. {}", self.0)
    }
}
impl std::error::Error for Unavailable {}
impl Runtime {
    pub fn run<T>(
        &self,
        home: &std::path::Path,
        task: impl FnOnce(&mut worker::Worker) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let mut current = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("Calculator stopped. Restart the application."))?;
        let installation = update::Installation::new(home)?;
        let active = installation
            .selection()
            .map_err(|e| Unavailable(e.to_string()))?
            .active;
        if current
            .as_ref()
            .is_none_or(|s| s.active != active || s.directory != installation.directory)
        {
            *current = None;
            let process = installation
                .open_id(&active)
                .map_err(|e| Unavailable(e.to_string()))?;
            *current = Some(Running {
                directory: installation.directory.clone(),
                active: active.clone(),
                process,
            });
        }
        // A separate CLI or window may have switched the selected calculator.
        // Old jobs can finish on the pinned worker, but their values are stale.
        let result = task(&mut current.as_mut().unwrap().process).and_then(|value| {
            anyhow::ensure!(
                installation.selection()?.active == active,
                "Calculator changed. Retry with the new version."
            );
            Ok(value)
        });
        if result.is_err() {
            *current = None
        }
        result
    }
}
