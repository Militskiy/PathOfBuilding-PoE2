//! Optional metadata from the same PoB calculation as the totals. Large
//! discovery tables are requested once per plan, never in the loot path.
use super::Stats;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Discovery {
    pub radius: u32,
    pub nodes: Vec<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reading {
    pub stats: Stats,
    pub progress: Progress,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub group: usize,
    pub gem_id: Option<String>,
    pub gem_level: Option<u32>,
    pub support_count: usize,
    pub supported: BTreeMap<String, bool>,
    pub families: BTreeMap<String, bool>,
    pub allocated: BTreeMap<String, serde_json::Value>,
    pub allocated_names: BTreeMap<String, String>,
    pub tree_version: String,
    pub points_used: usize,
    pub required_level: u32,
    pub required_by: Option<String>,
    pub paths: BTreeMap<String, Route>,
    pub nodes: BTreeMap<String, Node>,
    pub levels: BTreeMap<String, BTreeMap<String, f64>>,
    pub supports: BTreeMap<String, Support>,
    pub tags: BTreeMap<String, bool>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Route {
    pub root: u32,
    pub route: Vec<u32>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub attribute: bool,
    pub notable: bool,
    pub effect: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Support {
    pub gem_id: String,
    pub variant_id: Option<String>,
    pub skill_id: String,
    pub tier: u32,
    pub families: BTreeMap<String, bool>,
    pub description: Option<String>,
    pub level: Option<u32>,
}
