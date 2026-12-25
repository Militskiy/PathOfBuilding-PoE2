//! Open the originals only as files. Rebuild SQLite's shared-memory index
//! beside a private main/WAL copy, never beside the player's database.
use super::{Report, checked, verify};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

const MAIN: &str = "assistant.sqlite3";
const WAL: &str = "assistant.sqlite3-wal";
const TABLES: &[(&str, &str)] = &[
    ("characters", "name league state"),
    ("history", "seq name league stamp event changes gear"),
    ("searches", "name league label payload"),
    ("stash_batches", "id league tab source created entries"),
    (
        "stash_items",
        "id league tab source observed fingerprint item slots",
    ),
    (
        "currency_log",
        "id league tab code quantity observed source",
    ),
    ("loot_versions", "id name league fingerprint item details"),
    ("loot_spend", "before_id after_id spent_ex stamp"),
    (
        "purchases",
        "id name league label listing_id fingerprint item ask paid observed recorded available current_item",
    ),
    ("build_restore", "name league previous applied"),
    ("character_pages", "name league url"),
    (
        "unique_prices",
        "league name base variant corrupted kind source observed unit amount listing_count",
    ),
    ("market_attempts", "league started finished error"),
    ("market_snapshots", "league refreshed categories"),
    (
        "economy_unique",
        "league name base variant corrupted kind source observed unit amount listing_count category",
    ),
    ("exchange_cache", "league payload"),
    ("exchange_prices", "league code observed details"),
    ("exchange_quotes", "league code buy sell observed"),
    ("catalog", "kind key name data"),
    ("base_pool", "base pool"),
    (
        "affixes",
        "pool kind family mod level tier effect groups_json",
    ),
];
fn schema(db: &Connection) -> Result<BTreeMap<String, usize>> {
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA temp_store=MEMORY;")?;
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let app: i64 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
    ensure!(
        version == 0 && app == 0,
        "Unsupported legacy version or application"
    );
    let objects=db.query_row("SELECT count(*) FROM sqlite_schema WHERE type IN ('trigger','view') OR upper(sql) LIKE 'CREATE VIRTUAL%'",
        [],|r|r.get::<_,i64>(0))?;
    ensure!(
        objects == 0,
        "Unsupported executable objects in legacy schema"
    );
    let mut counts = BTreeMap::new();
    for row in db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")?
        .query_map([], |r| r.get::<_, String>(0))?
    {
        let table = row?;
        let Some((name, columns)) = TABLES.iter().find(|(k, _)| *k == table) else {
            bail!("Unrecognized legacy table. Import requires a matching schema.")
        };
        let fields = db
            .prepare("SELECT name FROM pragma_table_xinfo(?) ORDER BY cid")?
            .query_map([name], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(
            fields.join(" ") == *columns,
            "Unsupported columns in {name}"
        );
        let count = db.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| {
            r.get::<_, i64>(0)
        })?;
        counts.insert(table, count.try_into()?);
    }
    for (name, _) in &TABLES[..9] {
        ensure!(
            counts.contains_key(*name),
            "Missing required legacy table {name}"
        )
    }
    for name in ["base_pool", "affixes"] {
        ensure!(
            counts.contains_key(name) == counts.contains_key("catalog"),
            "Incomplete legacy catalog"
        )
    }
    verify(db)?;
    Ok(counts)
}
fn add(paths: &mut Vec<PathBuf>, root: &Path, path: PathBuf) -> Result<()> {
    if path.try_exists()? {
        checked(&path)?;
        ensure!(path.is_file(), "Expected a regular legacy file");
        paths.push(path.strip_prefix(root)?.to_owned());
    }
    Ok(())
}
pub fn digest_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
}
fn inputs(root: &Path) -> Result<Vec<PathBuf>> {
    checked(root)?;
    ensure!(
        root.is_dir(),
        "Choose the directory containing assistant.sqlite3"
    );
    let journal = root.join("assistant.sqlite3-journal");
    if journal.try_exists()? {
        checked(&journal)?;
        ensure!(
            journal.metadata()?.len() == 0,
            "A legacy transaction is active or needs recovery. Close the legacy writer and recover a copy first."
        )
    }
    let mut paths = vec![];
    for file in [
        MAIN,
        WAL,
        "loot-rules.json",
        "desktop-skills.json",
        "character-list.json",
    ] {
        add(&mut paths, root, root.join(file))?
    }
    ensure!(
        paths.iter().any(|p| p == Path::new(MAIN)),
        "Missing assistant.sqlite3"
    );
    for name in ["rates", "loot-prices"] {
        let dir = root.join(name);
        if !dir.try_exists()? {
            continue;
        }
        checked(&dir)?;
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if name == "rates" {
                if path.extension().is_some_and(|s| s == "json")
                    && path
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .is_some_and(digest_id)
                {
                    add(&mut paths, root, path)?
                }
                continue;
            }
            if !path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(digest_id)
            {
                continue;
            }
            checked(&path)?;
            for e in fs::read_dir(&path)? {
                let p = e?.path();
                if let Some(n) = p.file_name().and_then(|s| s.to_str())
                    && n.ends_with(".json")
                    && (n == "exchange.json"
                        || n.strip_suffix(".json")
                            .unwrap()
                            .trim_end_matches(".broader")
                            .bytes()
                            .all(|v| v == b'-' || v.is_ascii_hexdigit()))
                {
                    add(&mut paths, root, p)?;
                }
            }
        }
    }
    ensure!(paths.len() <= 50000, "Too many companion files");
    paths.sort();
    Ok(paths)
}
fn copy(root: &Path, paths: &[PathBuf], target: Option<&Path>) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"PoB2-optimizer legacy v1\0");
    let mut buffer = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    for name in paths {
        let path = root.join(name);
        checked(&path)?;
        let mut input = File::open(&path)?;
        let before = input.metadata()?;
        let max = if name == Path::new(MAIN) || name == Path::new(WAL) {
            2_000_000_000
        } else {
            8_000_000
        };
        ensure!(before.len() <= max, "Legacy input exceeds its size limit");
        total += before.len();
        ensure!(total <= 4_000_000_000, "Legacy source too large");
        hash.update(name.to_string_lossy().replace('\\', "/").as_bytes());
        hash.update([0]);
        hash.update(before.len().to_le_bytes());
        let mut out = if let Some(dir) = target {
            let file = dir.join(name);
            fs::create_dir_all(file.parent().unwrap())?;
            Some(File::create_new(file)?)
        } else {
            None
        };
        let mut remaining = before.len();
        while remaining > 0 {
            let len = remaining.min(buffer.len() as u64) as usize;
            input.read_exact(&mut buffer[..len])?;
            hash.update(&buffer[..len]);
            if let Some(f) = out.as_mut() {
                f.write_all(&buffer[..len])?
            }
            remaining -= len as u64;
        }
        let after = input.metadata()?;
        ensure!(
            before.len() == after.len() && before.modified()? == after.modified()?,
            "Legacy writer changed the source. Retry the preview."
        );
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub struct Snapshot {
    pub db: Connection,
    pub companions: Vec<PathBuf>,
    pub dir: TempDir,
    pub report: Report,
}
impl Snapshot {
    pub fn capture(root: &Path) -> Result<Self> {
        let paths = inputs(root)?;
        let dir = tempfile::Builder::new().prefix("pob2-preview-").tempdir()?;
        ensure!(
            !dir.path().canonicalize()?.starts_with(root.canonicalize()?),
            "Choose a source separate from temporary storage"
        );
        let id = copy(root, &paths, Some(dir.path()))?;
        ensure!(
            paths == inputs(root)? && id == copy(root, &paths, None)? && paths == inputs(root)?,
            "Legacy files changed while taking a snapshot. Close the writer and retry."
        );
        let wal = dir.path().join(WAL);
        let wal_bytes = if wal.try_exists()? {
            wal.metadata()?.len()
        } else {
            0
        };
        let db_path = dir.path().join(MAIN);
        let mut header = [0; 16];
        File::open(&db_path)?.read_exact(&mut header)?;
        ensure!(
            &header == b"SQLite format 3\0",
            "Invalid legacy SQLite header"
        );
        let db = Connection::open(&db_path).context("Cannot open isolated legacy copy")?;
        let counts = schema(&db)?;
        let companions = paths
            .into_iter()
            .filter(|n| n != Path::new(MAIN) && n != Path::new(WAL))
            .collect::<Vec<_>>();
        let report = Report {
            fingerprint: id,
            wal_bytes,
            counts,
            companions: companions.len(),
            ..Report::default()
        };
        Ok(Self {
            db,
            dir,
            companions,
            report,
        })
    }
}
