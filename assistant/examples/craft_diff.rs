//! Print an audit for two offline projections before accepting a new patch.
//! Usage: cargo run --example craft_diff -- PREVIOUS.zlib CANDIDATE.zlib
use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, path::Path};

type Records = BTreeMap<String, Value>;
struct Snapshot {
    hash: String,
    data: Value,
}
impl Snapshot {
    fn load(path: &Path) -> Result<Self> {
        let file = std::fs::read(path)?;
        ensure!(file.len() <= 16 * 1024 * 1024, "Unexpected compressed size");
        let hash = hex::encode(Sha256::digest(&file));
        let mut bytes = Vec::new();
        ZlibDecoder::new(file.as_slice())
            .take(64 * 1024 * 1024)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() < 64 * 1024 * 1024, "Unexpected projection size");
        let data: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            data["version"].is_string() && data["pools"].is_object(),
            "Unknown projection"
        );
        Ok(Self { hash, data })
    }
    fn records(&self, kind: &str) -> Result<Records> {
        let part = if kind == "affix_pools" { "bases" } else { kind };
        let map = self.data[part]
            .as_object()
            .context("Incomplete projection")?;
        let mut result = Records::new();
        for (key, value) in map {
            let record = match kind {
                "bases" => {
                    let mut obj = value.clone();
                    obj.as_object_mut().context("Invalid base")?.remove("pool");
                    obj
                }
                // Compare membership, levels, tiers and groups even when the SQLite
                // pool numbers changed. Each affected equipment base is listed once.
                "affix_pools" => {
                    let pool = value["pool"].as_u64().context("Invalid pool")?.to_string();
                    let raw = &self.data["pools"][pool];
                    ensure!(raw.is_array(), "Missing modifier data");
                    Value::String(hex::encode(Sha256::digest(serde_json::to_vec(raw)?)))
                }
                _ => value.clone(),
            };
            result.insert(key.clone(), record);
        }
        Ok(result)
    }
}
fn diff(old: &Records, new: &Records) -> Value {
    let added = new
        .keys()
        .filter(|k| !old.contains_key(*k))
        .collect::<Vec<_>>();
    let removed = old
        .keys()
        .filter(|k| !new.contains_key(*k))
        .collect::<Vec<_>>();
    let changed = new
        .keys()
        .filter(|k| old.get(*k).is_some_and(|v| v != &new[*k]))
        .collect::<Vec<_>>();
    json!({"old":old.len(),"new":new.len(),"added":added,"removed":removed,"changed":changed})
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let old = Snapshot::load(Path::new(
        &args.next().context("Pass the previous projection")?,
    ))?;
    let new = Snapshot::load(Path::new(
        &args.next().context("Pass the candidate projection")?,
    ))?;
    ensure!(args.next().is_none(), "Expected two paths");
    let mut report = json!({
        "previous":{"patch":old.data["version"],"essence":old.data["essence_sha"],"sha256":old.hash},
        "candidate":{"patch":new.data["version"],"essence":new.data["essence_sha"],"sha256":new.hash},
        "review_required":old.hash!=new.hash
    });
    for kind in [
        "source",
        "materials",
        "descriptions",
        "essences",
        "augments",
        "bases",
        "affix_pools",
    ] {
        report[kind] = diff(&old.records(kind)?, &new.records(kind)?);
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
