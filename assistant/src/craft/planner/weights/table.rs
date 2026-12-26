//! Shared format for the offline profile auditor and planner.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    PoE2db,
    Override,
    Patch,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub source: Source,
    pub modifier: String,
    pub source_tier: u32,
    pub primary: u32,
    pub alternate: Option<u32>,
    pub provisional: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub class: String,
    pub label: String,
    pub variant: String,
    pub reference: String,
    pub pools: Vec<u32>,
    pub page: String,
    pub url: String,
    pub blob: String,
    pub rows: BTreeMap<String, Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tables {
    pub catalog: String,
    pub date: String,
    pub overrides_blob: String,
    pub profiles: Vec<Model>,
}
