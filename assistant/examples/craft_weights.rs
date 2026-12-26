//! Build the offline weight profiles. Input is a folder of the 27
//! unmodified public JSON files pinned in data/crafting/weight-sources.json.
//! The program does no networking. Use the documented review before release.
#[path = "weights/identity.rs"]
mod identity;
#[path = "../src/craft/planner/weights/table.rs"]
mod table;

use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::ZlibEncoder};
use identity::{Identity, Tier};
use pob2_optimizer::{
    craft::planner::{CATALOG_REVISION, Modifier, library},
    pack::digest,
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};
use table::{Entry, Model, Source, Tables};

#[derive(Deserialize)]
struct Pins {
    project: String,
    commit: String,
    path: String,
    date: String,
    catalog: String,
    files: BTreeMap<String, File>,
}
#[derive(Deserialize)]
struct File {
    blob: String,
    sha256: String,
}
impl Pins {
    fn load<T: serde::de::DeserializeOwned>(&self, folder: &Path, key: &str) -> Result<T> {
        ensure!(key.bytes().all(|c| c.is_ascii_lowercase() || c == b'-'));
        let directory = if key != "weight-overrides" && folder.join("classes").is_dir() {
            folder.join("classes")
        } else {
            folder.to_path_buf()
        };
        let path = directory.join(format!("{key}.json"));
        let data = fs::read_to_string(&path)
            .with_context(|| path.display().to_string())?
            .replace("\r\n", "\n");
        ensure!(
            digest(&data) == self.files[key].sha256,
            "Unreviewed source change in {key}"
        );
        Ok(serde_json::from_str(&data)?)
    }
}
#[derive(Deserialize)]
struct Class {
    schema: u32,
    class: String,
    pages: Vec<Page>,
    bases: Vec<Base>,
    mods: Vec<Affix>,
}
#[derive(Deserialize)]
struct Page {
    variant: String,
    url: String,
    fetched: String,
}
#[derive(Deserialize)]
struct Base {
    name: String,
    variant: String,
}
#[derive(Deserialize)]
struct Affix {
    id: String,
    section: String,
    kind: String,
    family: Vec<String>,
    lines: Vec<String>,
    tiers: BTreeMap<String, Vec<Tier>>,
}
#[derive(Deserialize)]
struct Overrides {
    schema: u32,
    rows: Vec<Weight>,
}
#[derive(Deserialize)]
struct Weight {
    class: String,
    variant: String,
    #[serde(rename = "mod")]
    modifier: String,
    tier: u32,
    weight: u32,
    poe2db: u32,
    source: String,
    read: String,
    patch: Option<String>,
    #[serde(default)]
    estimate: bool,
}
type Corrections = BTreeMap<(String, String, String, u32), Weight>;

fn observations(
    raw: &Class,
    page: &Page,
    corrections: &mut Corrections,
) -> Result<BTreeMap<Identity, Entry>> {
    let mut map = BTreeMap::new();
    for m in raw.mods.iter().filter(|m| m.section == "normal") {
        let Some(tiers) = m.tiers.get(&page.variant) else {
            continue;
        };
        for t in tiers {
            let key = Identity::from_observation(&m.id, &m.kind, &m.family, &m.lines, t)?;
            let correction = corrections.remove(&(
                raw.class.clone(),
                page.variant.clone(),
                m.id.clone(),
                t.tier,
            ));
            let (source, primary, provisional) = if let Some(row) = correction {
                ensure!(
                    row.poe2db == t.weight
                        && row.read == page.fetched
                        && row.source == "Craft of Exile 2",
                    "Correction mismatch for {} {}",
                    raw.class,
                    m.id
                );
                let kind = if let Some(patch) = row.patch {
                    ensure!(patch == "1.0.1" && t.weight > 1, "Unreviewed patch change");
                    Source::Patch
                } else {
                    ensure!(t.weight == 1, "Unexpected correction for a non-placeholder");
                    Source::Override
                };
                (kind, row.weight, row.estimate)
            } else {
                (Source::PoE2db, t.weight, false)
            };
            ensure!(
                primary > 1,
                "Unresolved placeholder for {} {} T{}",
                raw.class,
                m.id,
                t.tier
            );
            ensure!(
                map.insert(
                    key,
                    Entry {
                        source,
                        modifier: m.id.clone(),
                        source_tier: t.tier,
                        primary,
                        alternate: None,
                        provisional
                    }
                )
                .is_none(),
                "Ambiguous public modifier for {}",
                m.id
            );
        }
    }
    ensure!(!map.is_empty());
    Ok(map)
}

// Public class names differ from catalog IDs. Infer the ID only when the
// overlapping base names agree. Exact pool membership still gates every base.
fn identify(raw: &Class, page: &Page) -> Result<String> {
    let mut classes = raw
        .bases
        .iter()
        .filter(|b| b.variant == page.variant)
        .filter_map(|b| library().bases.get(&b.name))
        .map(|b| b.class.clone())
        .collect::<BTreeSet<_>>();
    ensure!(
        classes.len() == 1,
        "Ambiguous or missing class {}",
        raw.class
    );
    Ok(classes.pop_first().unwrap())
}
fn compatible(class: &str, expected: &BTreeMap<Identity, Entry>) -> Result<(String, Vec<u32>)> {
    let mut checked = BTreeSet::new();
    let mut matches = Vec::new();
    let mut reference: Option<String> = None;
    for (name, base) in library().bases.iter().filter(|(_, b)| b.class == class) {
        if !checked.insert(base.pool) {
            continue;
        }
        let pool = library().pool(name)?;
        if pool.len() != expected.len() {
            continue;
        }
        let keys = pool
            .iter()
            .map(Identity::from_game)
            .collect::<Result<BTreeSet<_>>>()?;
        if !keys.iter().eq(expected.keys()) {
            continue;
        }
        if let Some(other) = &reference {
            ensure!(
                library().pool(other)? == pool,
                "Same descriptions, different pool IDs in {class}"
            );
        } else {
            reference = Some(name.clone());
        }
        matches.push(base.pool);
    }
    matches.sort();
    Ok((
        reference
            .with_context(|| format!("No full {}-row pool matched {class}", expected.len()))?,
        matches,
    ))
}
// Retain the six independently reviewed profiles as regression fixtures. The
// alternate sword inference can only be applied against the original base rows.
fn verify_known(m: &Modifier, row: &mut Entry, prior: &Value) -> Result<()> {
    let family = &prior["families"][&m.family];
    let i = usize::try_from(m.tier.checked_sub(1).context("Zero tier")?)?;
    ensure!(
        family["source"] == row.modifier
            && family["levels"][i] == m.level
            && family["primary"][i] == row.primary
            && row.provisional
                == family["estimates"]
                    .as_array()
                    .context("Missing provisional tiers")?
                    .iter()
                    .any(|t| t == m.tier),
        "Previously verified tier changed at {} T{}",
        m.family,
        m.tier
    );
    if !family["alternate"].is_null() {
        let alt = family["alternate"][i]
            .as_u64()
            .context("Missing alternate value")?;
        ensure!(alt > 1);
        row.alternate = Some(alt.try_into()?);
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let folder = PathBuf::from(
        args.next()
            .context("Pass the folder of pinned class files")?,
    );
    let output = PathBuf::from(args.next().context("Pass the output file")?);
    ensure!(args.next().is_none(), "Expected two paths");
    let pins: Pins = serde_json::from_str(include_str!("../data/crafting/weight-sources.json"))?;
    let old: BTreeMap<String, Value> =
        serde_json::from_str(include_str!("../data/crafting/weights.json"))?;
    ensure!(
        pins.catalog == CATALOG_REVISION,
        "Review the changed crafting catalog first"
    );
    let original: Overrides = pins.load(&folder, "weight-overrides")?;
    ensure!(original.schema == 1);
    let mut corrections = Corrections::new();
    for row in original.rows.into_iter().filter(|r| r.class != "Traps") {
        ensure!(
            corrections
                .insert(
                    (
                        row.class.clone(),
                        row.variant.clone(),
                        row.modifier.clone(),
                        row.tier
                    ),
                    row
                )
                .is_none(),
            "Duplicate correction"
        );
    }
    let mut matched = BTreeSet::new();
    let mut tables = Tables {
        catalog: pins.catalog.clone(),
        date: pins.date.clone(),
        overrides_blob: pins.files["weight-overrides"].blob.clone(),
        profiles: Vec::new(),
    };
    let mut used = BTreeSet::new();
    for (file, pin) in pins.files.iter().filter(|(k, _)| *k != "weight-overrides") {
        let raw: Class = pins.load(&folder, file)?;
        ensure!(raw.schema == 1);
        for page in &raw.pages {
            ensure!(page.fetched == pins.date && page.url.starts_with("https://poe2db.tw/us/"));
            let class = identify(&raw, page)?;
            let mut observed = observations(&raw, page, &mut corrections)?;
            let (reference, pools) = compatible(&class, &observed)
                .with_context(|| format!("{} {}", raw.class, page.variant))?;
            for &pool in &pools {
                ensure!(
                    used.insert((class.clone(), pool)),
                    "Ambiguous pool {pool} in {class}"
                );
            }
            let prior = old
                .get(&class)
                .filter(|v| v["source_variant"] == page.variant);
            if let Some(prior) = prior {
                ensure!(matched.insert(class.clone()));
                ensure!(
                    prior["class"] == raw.class && prior["pools"] == serde_json::to_value(&pools)?,
                    "Reference pool changed for {class}"
                );
            }
            let mut rows = BTreeMap::new();
            for m in library().pool(&reference)? {
                let mut row = observed
                    .remove(&Identity::from_game(m)?)
                    .context("Unmatched row")?;
                if let Some(prior) = prior {
                    verify_known(m, &mut row, prior)?
                }
                ensure!(
                    rows.insert(m.id.clone(), row).is_none(),
                    "Duplicate game ID"
                );
            }
            ensure!(observed.is_empty(), "Unused observation");
            let url = format!(
                "{}/blob/{}/{}/classes/{}.json",
                pins.project, pins.commit, pins.path, file
            );
            tables.profiles.push(Model {
                class,
                label: raw.class.clone(),
                variant: page.variant.clone(),
                page: page.url.clone(),
                url,
                blob: pin.blob.clone(),
                reference,
                pools,
                rows,
            });
        }
    }
    ensure!(
        matched.len() == old.len() && corrections.is_empty(),
        "Missing prior profile or unconsumed override"
    );
    let rows = tables
        .profiles
        .iter()
        .flat_map(|m| m.rows.values())
        .collect::<Vec<_>>();
    let counts = [Source::PoE2db, Source::Override, Source::Patch]
        .map(|s| rows.iter().filter(|r| r.source == s).count());
    let defaults = rows.iter().filter(|r| r.provisional).count();
    let bases = library()
        .bases
        .values()
        .filter(|b| used.contains(&(b.class.clone(), b.pool)))
        .count();
    println!(
        "{} profiles, {bases} matching bases, {} tiers. Raw, filled and corrected {counts:?}. {defaults} possible defaults.",
        tables.profiles.len(),
        rows.len()
    );
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    serde_json::to_writer(&mut z, &tables)?;
    let result = z.finish()?;
    println!("{} bytes, SHA-256 {}", result.len(), digest(&result));
    fs::write(output, result)?;
    Ok(())
}
