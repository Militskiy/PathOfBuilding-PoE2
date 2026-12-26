//! Relative mass from the reviewed data table. Eligibility sentinels in the
//! original game files are never converted into relative weights.
mod table;
use super::{CATALOG_REVISION, Item, Modifier, library};
use flate2::read::ZlibDecoder;
use serde::Serialize;
use std::sync::LazyLock;
pub(crate) use table::Model;
use table::{Source, Tables};

const OVERRIDES_URL: &str = "https://github.com/S-Borkowski/ExilePact2/blob/4b288edff92b11f6c2934fe3356b05451aca98a3/apps/crafting-helper/data/weight-overrides.json";
const ALTERNATE_SOURCE: &str =
    "https://github.com/Dboire9/POE2_HTC/blob/main/docs/refresh-1.0.0-inferred-weights.md";
const OVERRIDES_BLOB: &str = "5451802e9ef8b02775a42e5c471bcd03443c7b7f";
const ALT_REV: &str = "1628beb21df422e5f41186d5d6750b1fada4d948";
pub const WEIGHT_REVISION: &str =
    "3e309c213c41888863cb194ac2aac7727d5fc4bfbc36361e647106e6cf79f763";
const INPUT: &[u8] = include_bytes!("../../../data/crafting/weight-pools.zlib");
const DATA: &str = "1.0.1.2.2";
fn reviewed(bytes: &[u8]) -> Option<Tables> {
    if crate::pack::digest(bytes) != WEIGHT_REVISION {
        return None;
    }
    let tables: Tables = serde_json::from_reader(ZlibDecoder::new(bytes)).ok()?;
    (tables.catalog == CATALOG_REVISION
        && tables.overrides_blob == OVERRIDES_BLOB
        && tables.date == "2026-12-24")
        .then_some(tables)
}
static TABLE: LazyLock<Option<Tables>> = LazyLock::new(|| reviewed(INPUT));

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Evidence {
    pub class: String,
    pub variant: String,
    pub primary: &'static str,
    pub patch: &'static str,
    pub source: String,
    pub revision: String,
    pub page: String,
    pub profiles_sha256: &'static str,
    pub overrides: usize,
    pub patch_adjustments: usize,
    pub overrides_url: Option<&'static str>,
    pub overrides_blob: Option<&'static str>,
    pub overrides_patch: Option<&'static str>,
    pub tiers: usize,
    pub defaults: usize,
    pub alternative: Option<&'static str>,
    pub alternative_revision: Option<&'static str>,
    pub differences: usize,
}
impl Evidence {
    pub fn note(&self) -> String {
        let sensitivity = if self.alternative.is_some() {
            format!(
                " Alternate inference differs on {} tiers.",
                self.differences
            )
        } else {
            String::new()
        };
        format!(
            "Community estimate · {} · {} · 24 Dec 2026 · {} tiers checked against {} · {} possible defaults.{} No official weights.",
            self.class, self.primary, self.tiers, DATA, self.defaults, sensitivity
        )
    }
    pub fn detail(&self) -> String {
        let patch = self
            .overrides_patch
            .map_or_else(String::new, |p| format!(" · adjustments from {p}"));
        format!(
            "{} · {} · {} PoE2DB weights · {} placeholder replacements · {} patch adjustments{patch}",
            self.class,
            self.variant,
            self.tiers - self.overrides - self.patch_adjustments,
            self.overrides,
            self.patch_adjustments
        )
    }
}
impl Model {
    pub fn for_item(item: &Item) -> Option<&'static Self> {
        if library().version != DATA || item.check_ready().is_err() {
            return None;
        }
        let mut profiles = TABLE
            .as_ref()?
            .profiles
            .iter()
            .filter(|m| m.class == item.spec.class && m.pools.contains(&item.spec.pool));
        let model = profiles.next()?;
        let rows = item.pool();
        // A shared class or pool number is insufficient. Verify exact roster,
        // group membership, tier, effect, level and the complete denominator.
        if profiles.next().is_some()
            || library().pool(&model.reference).ok()? != rows
            || model.rows.len() != rows.len()
            || !rows.iter().all(|m| {
                model.rows.get(&m.id).is_some_and(|v| {
                    v.primary > 1
                        && v.alternate.is_none_or(|a| a > 1)
                        && !v.modifier.is_empty()
                        && v.source_tier > 0
                })
            })
        {
            return None;
        }
        Some(model)
    }
    pub fn has_alternate(&self) -> bool {
        self.rows
            .values()
            .any(|r| r.alternate.is_some_and(|v| v != r.primary))
    }
    pub fn info(&self) -> Evidence {
        let differences = self
            .rows
            .values()
            .filter(|r| r.alternate.is_some_and(|v| v != r.primary))
            .count();
        let overrides = self
            .rows
            .values()
            .filter(|r| r.source == Source::Override)
            .count();
        let adjusted = self
            .rows
            .values()
            .filter(|r| r.source == Source::Patch)
            .count();
        let correction = overrides + adjusted > 0;
        let primary = if !correction {
            "PoE2DB via ExilePact2"
        } else if overrides + adjusted == self.rows.len() {
            "Craft of Exile 2 via ExilePact2"
        } else {
            "PoE2DB and Craft of Exile 2 via ExilePact2"
        };
        Evidence {
            class: self.label.clone(),
            variant: self.variant.clone(),
            primary,
            patch: DATA,
            source: self.url.clone(),
            revision: self.blob.clone(),
            page: self.page.clone(),
            profiles_sha256: WEIGHT_REVISION,
            overrides,
            patch_adjustments: adjusted,
            overrides_url: correction.then_some(OVERRIDES_URL),
            overrides_blob: correction.then_some(OVERRIDES_BLOB),
            overrides_patch: correction.then_some("1.0.1.1"),
            tiers: self.rows.len(),
            defaults: self.rows.values().filter(|r| r.provisional).count(),
            alternative: (differences > 0).then_some(ALTERNATE_SOURCE),
            alternative_revision: (differences > 0).then_some(ALT_REV),
            differences,
        }
    }
    pub fn weight(&self, m: &Modifier, alternate: bool) -> u32 {
        let row = &self.rows[&m.id];
        if alternate {
            row.alternate.unwrap_or(row.primary)
        } else {
            row.primary
        }
    }
    pub fn provisional(&self, m: &Modifier) -> bool {
        self.rows[&m.id].provisional
    }
    pub fn provenance(&self, m: &Modifier) -> (&'static str, String, u32) {
        let e = &self.rows[&m.id];
        let source = match e.source {
            Source::PoE2db => "PoE2DB",
            Source::Override => "Craft of Exile 2",
            Source::Patch => "Craft of Exile 2 · 1.0.1 adjustment",
        };
        (source, e.modifier.clone(), e.source_tier)
    }
}

#[cfg(test)]
#[test]
fn unreviewed_weights_are_quarantined() {
    assert!(reviewed(&INPUT[..INPUT.len() - 4]).is_none());
    let t = TABLE.as_ref().unwrap();
    assert_eq!(t.profiles.len(), 47);
    assert_eq!(t.profiles.iter().map(|m| m.rows.len()).sum::<usize>(), 7072);
}
