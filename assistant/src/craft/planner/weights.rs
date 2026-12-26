//! Relative mass from the reviewed data table. Eligibility sentinels in the
//! original game files are never converted into relative weights.
use super::{Item, Modifier, library};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

pub const PRIMARY_SOURCE: &str = "https://github.com/S-Borkowski/ExilePact2/blob/main/apps/crafting-helper/data/weight-overrides.json";
pub const ALTERNATE_SOURCE: &str =
    "https://github.com/Dboire9/POE2_HTC/blob/main/docs/refresh-1.0.0-inferred-weights.md";
pub const PRIMARY_REV: &str = "5451802e9ef8b02775a42e5c471bcd03443c7b7f";
pub const ALT_REV: &str = "1628beb21df422e5f41186d5d6750b1fada4d948";
const DATA: &str = "1.0.1.2.2";
#[derive(Deserialize)]
struct Family {
    source: String,
    levels: Vec<u32>,
    primary: Vec<u32>,
    alternate: Option<Vec<u32>>,
    estimates: Vec<u32>,
}
#[derive(Deserialize)]
pub(crate) struct Model {
    class: String,
    source_variant: String,
    reference: String,
    pools: Vec<u32>,
    families: BTreeMap<String, Family>,
}
static TABLE: LazyLock<BTreeMap<String, Model>> = LazyLock::new(|| {
    serde_json::from_slice(include_bytes!("../../../data/crafting/weights.json"))
        .expect("reviewed weight tables")
});
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Evidence {
    pub class: String,
    pub variant: String,
    pub primary: &'static str,
    pub patch: &'static str,
    pub source: &'static str,
    pub revision: &'static str,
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
            "Community estimate · {} · {} · {} tiers checked against {} · {} possible defaults.{} No official weights.",
            self.class, self.primary, self.tiers, DATA, self.defaults, sensitivity
        )
    }
}
impl Model {
    pub fn for_item(item: &Item) -> Option<&'static Self> {
        let model = TABLE.get(&item.spec.class)?;
        let rows = item.pool();
        // Pin both the base class and every member's level and tier. A single
        // new or missing tier invalidates the denominator for this profile.
        if library().version != DATA
            || !model.pools.contains(&item.spec.pool)
            || library().pool(&model.reference).ok()? != rows
            || model
                .families
                .values()
                .map(|g| g.levels.len())
                .sum::<usize>()
                != rows.len()
        {
            return None;
        }
        for m in rows {
            let family = model.families.get(&m.family)?;
            let index = m.tier.checked_sub(1)? as usize;
            if family.levels.get(index) != Some(&m.level)
                || family.source.is_empty()
                || family.primary.get(index).is_none_or(|v| *v == 0)
                || family
                    .alternate
                    .as_ref()
                    .is_some_and(|v| v.get(index).is_none_or(|x| *x == 0))
            {
                return None;
            }
        }
        Some(model)
    }
    pub fn info(&self) -> Evidence {
        let differences = self
            .families
            .values()
            .filter_map(|f| {
                f.alternate
                    .as_ref()
                    .map(|a| f.primary.iter().zip(a).filter(|(x, y)| x != y).count())
            })
            .sum();
        Evidence {
            class: self.class.clone(),
            variant: self.source_variant.clone(),
            primary: "Craft of Exile 2 via ExilePact2 · 2026-12-24",
            patch: "1.0.1.1",
            source: PRIMARY_SOURCE,
            revision: PRIMARY_REV,
            tiers: self.families.values().map(|g| g.levels.len()).sum(),
            defaults: self.families.values().map(|g| g.estimates.len()).sum(),
            alternative: (differences > 0).then_some(ALTERNATE_SOURCE),
            alternative_revision: (differences > 0).then_some(ALT_REV),
            differences,
        }
    }
    pub fn weight(&self, m: &Modifier, alternate: bool) -> u32 {
        let f = &self.families[&m.family];
        let table = if alternate {
            f.alternate.as_ref().unwrap_or(&f.primary)
        } else {
            &f.primary
        };
        table[m.tier as usize - 1]
    }
    pub fn provisional(&self, m: &Modifier) -> bool {
        self.families[&m.family].estimates.contains(&m.tier)
    }
}
