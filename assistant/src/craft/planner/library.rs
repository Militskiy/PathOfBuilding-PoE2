//! Offline projection of catalog::pool. Only loaded by a planner worker.
use super::Side;
use crate::catalog;
use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::Read, path::Path, sync::LazyLock};

pub const RULES: &str = "1.0.1.2.2/7";
pub const CATALOG_REVISION: &str =
    "135dccec6cba4db52d501aba43ac0e7e0d26331af116be1aec4c7ab452684463";
const BYTES: &[u8] = include_bytes!("../../../data/crafting/catalog.zlib");
static MATCHES: LazyLock<bool> = LazyLock::new(|| {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(BYTES)) == CATALOG_REVISION
});
pub const ESSENCE_REVISION: &str =
    "2b7042ffe24cf53f35033355e50ffedd336389f0efa4f37861d85c3517402412";
pub const REVISION: &str = "c14083d742bdd069946ae201381389bbcf9848dd";
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hidden {
    pub id: String,
    pub stats: serde_json::Value,
    pub grants: serde_json::Value,
}
impl Hidden {
    pub fn display_only(&self) -> bool {
        matches!(
            self.id.as_str(),
            "ShieldImplicitDisplayRaiseShield1"
                | "BucklerImplicitDisplayParry1"
                | "SpearImplicitDisplaySpearThrow1"
                | "SwordImplicitDisplayOffHandParry1"
        ) && self.stats.as_array().is_some_and(Vec::is_empty)
            && self.grants.as_array().is_some_and(Vec::is_empty)
    }
    pub fn label(&self) -> String {
        if self.display_only() {
            return format!("Base ability · {} · no numeric modifier", self.id);
        }
        let stats = self
            .stats
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                format!(
                    "{} · {}–{}",
                    s["id"].as_str().unwrap_or("unknown"),
                    s["min"],
                    s["max"]
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("Hidden base effect · {} · {stats}", self.id)
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub id: String,
    pub class: String,
    pub drop_level: u32,
    pub tags: Vec<String>,
    pub implicits: Vec<String>,
    pub implicit_ids: Vec<String>,
    pub hidden: Vec<Hidden>,
    pub properties: serde_json::Value,
    pub requirements: serde_json::Value,
    pub pool: u32,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Modifier {
    pub side: Side,
    pub family: String,
    pub id: String,
    pub name: String,
    pub level: u32,
    pub tier: u32,
    pub effect: String,
    pub groups: Vec<String>,
}
impl Modifier {
    pub fn conflicts(&self, other: &Self) -> bool {
        self.family == other.family || self.groups.iter().any(|g| other.groups.contains(g))
    }
    pub fn label(&self) -> String {
        format!(
            "{} · T{} {} · {}",
            self.side.label(),
            self.tier,
            self.name,
            self.effect.replace('\n', " & ")
        )
    }
}
#[derive(Deserialize)]
pub struct Augment {
    pub level: u32,
    pub limit: serde_json::Value,
    pub effects: BTreeMap<String, Vec<String>>,
}
#[derive(Deserialize)]
pub struct Library {
    pub essence_sha: String,
    pub essences: BTreeMap<String, BTreeMap<String, String>>,
    pub augments: BTreeMap<String, Augment>,
    pub descriptions: BTreeMap<String, String>,
    pub version: String,
    pub source: BTreeMap<String, String>,
    pub materials: BTreeMap<String, (String, String)>,
    pub bases: BTreeMap<String, Base>,
    pools: BTreeMap<u32, Vec<Modifier>>,
}

pub fn library() -> &'static Library {
    static DATA: LazyLock<Library> = LazyLock::new(|| {
        let mut data = Vec::new();
        ZlibDecoder::new(BYTES)
            .read_to_end(&mut data)
            .expect("embedded crafting index");
        serde_json::from_slice(&data).expect("compiled crafting catalog")
    });
    &DATA
}

impl Library {
    pub fn pool(&self, base: &str) -> Result<&[Modifier]> {
        let b = self.bases.get(base).context(
            "Unknown or ambiguous base. Choose a released equipment base from the catalog.",
        )?;
        Ok(self
            .pools
            .get(&b.pool)
            .context("No verified modifier pool")?)
    }
    pub fn modifier(&self, base: &str, id: &str) -> Result<&Modifier> {
        self.pool(base)?
            .iter()
            .find(|m| m.id == id)
            .context("Modifier ID is not in this base's ordinary pool")
    }
    pub fn tier(&self, base: &str, family: &str, tier: u32) -> Result<&Modifier> {
        let family = alias(family);
        let mut matches = self
            .pool(base)?
            .iter()
            .filter(|m| m.family == family && m.tier == tier);
        let hit = matches
            .next()
            .context("Unknown family or tier on this base")?;
        ensure!(
            matches.next().is_none(),
            "Multiple modifiers share this tier. Choose a specific modifier ID."
        );
        Ok(hit)
    }
    pub(super) fn check_revision(&self) -> Result<()> {
        ensure!(
            *MATCHES
                && RULES.split('/').next() == Some(&self.version)
                && self.essence_sha == ESSENCE_REVISION,
            "Crafting catalog changed. Review the data and revalidate the rules before spending."
        );
        Ok(())
    }
    pub fn check_catalog(&self, home: &Path) -> Result<()> {
        self.check_revision()?;
        if let Some(db) = catalog::open(home)? {
            let record = catalog::by_id(&db, "source", "repoe")?
                .context("Unknown local catalog revision")?;
            let version: String = db.query_row(
                "SELECT name FROM records WHERE kind='source' AND id='repoe'",
                [],
                |r| r.get(0),
            )?;
            ensure!(
                version == self.version && record["sha256"] == serde_json::to_value(&self.source)?,
                "The local catalog changed. Review the patch and refresh the crafting rules before spending."
            );
        }
        Ok(())
    }
}
pub const SWORD: [&str; 6] = ["phys", "hybrid", "flat", "speed", "melee", "crit"];
pub fn alias(key: &str) -> &str {
    match key {
        "phys" => "LocalPhysicalDamagePercent",
        "hybrid" => "LocalIncreasedPhysicalDamagePercentAndAccuracyRating",
        "flat" => "LocalPhysicalDamage",
        "speed" => "LocalIncreasedAttackSpeed",
        "melee" => "GlobalIncreaseMeleeSkillGemLevelWeapon",
        "crit" => "LocalCriticalStrikeChance",
        "life" => "IncreasedLife",
        "mana" => "IncreasedMana",
        "fire" => "FireResistance",
        "cold" => "ColdResistance",
        "lightning" => "LightningResistance",
        "chaos" => "ChaosResistance",
        "movement" => "MovementVelocity",
        _ => key,
    }
}
