use super::{Report, checked, normalized, source::digest_id, verify};
use crate::{catalog, storage};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) const TABLES: &[&str] = &[
    "leagues",
    "preferences",
    "builds",
    "profiles",
    "journal",
    "level_reports",
    "manual_items",
    "socket_versions",
    "purchases",
    "purchased_versions",
    "searches",
    "batches",
    "owned",
    "currency_log",
    "drops",
    "reported_costs",
    "observations",
    "estimates",
    "rates",
    "unique_reviews",
    "market_attempts",
    "market_feeds",
    "overview_prices",
    "exchange_rows",
    "manual_quotes",
    "reference_prices",
    "legacy_records",
];
const DATA: &str = "optimizer.sqlite3";
const CATALOG: &str = "catalog.sqlite3";
const MANIFEST: &str = "receipt.json";
#[derive(Serialize, Deserialize)]
struct Receipt {
    report: Report,
    data_hash: String,
    catalog_hash: Option<String>,
    schema: u32,
}
fn digest(file: &Path) -> Result<String> {
    checked(file)?;
    let mut sha = Sha256::new();
    let mut input = File::open(file)?;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(format!("{:x}", sha.finalize()))
}
fn copy(input: &Path, dest: &Path) -> Result<String> {
    let mut out = File::create_new(dest)?;
    std::io::copy(&mut File::open(input)?, &mut out)?;
    out.sync_all()?;
    let hash = digest(dest)?;
    ensure!(hash == digest(input)?, "Incomplete backup");
    Ok(hash)
}
fn dir(home: &Path) -> PathBuf {
    home.join("v1").join("migrations")
}
fn parent(home: &Path, create: bool) -> Result<PathBuf> {
    // Check sidecars before any open, including status and recovery.
    for stem in [DATA, CATALOG] {
        for ext in ["", "-journal", "-wal", "-shm"] {
            let p = home.join("v1").join(format!("{stem}{ext}"));
            if fs::symlink_metadata(&p).is_ok() {
                checked(&p)?;
            }
        }
    }
    let result = dir(home);
    for path in [home, &home.join("v1"), &result] {
        if path.try_exists()? {
            checked(path)?;
            ensure!(path.is_dir(), "Migration path is occupied")
        } else if create {
            fs::create_dir_all(path)?;
            checked(path)?
        }
    }
    Ok(result)
}
pub(super) fn status(home: &Path) -> Result<Value> {
    let folder = parent(home, false)?;
    let db = storage::open(home, false)?;
    let mut list = vec![];
    if folder.try_exists()? {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().to_string();
            if !digest_id(&id) {
                continue;
            }
            let valid = load(&entry.path(), &id).is_ok();
            let applied: Option<i64> = db
                .query_row(
                    "SELECT applied FROM migration_runs WHERE fingerprint=?",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            list.push(json!({"fingerprint":id,"verified":valid,"applied":applied.map(storage::timestamp)}))
        }
    }
    Ok(json!({"backups":list}))
}
fn save(folder: &Path, location: &Path, local: &Path, report: &Report) -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("staging-")
        .tempdir_in(folder)?;
    let data = storage::database(local);
    let stamp =
        normalized(&data)?.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))?;
    let data_hash = copy(&data, &temp.path().join(DATA))?;
    let cat = catalog::path(local);
    let catalog_hash = cat
        .try_exists()?
        .then(|| copy(&cat, &temp.path().join(CATALOG)))
        .transpose()?;
    let receipt = Receipt {
        report: report.clone(),
        data_hash,
        catalog_hash,
        schema: stamp,
    };
    let mut meta = File::create_new(temp.path().join(MANIFEST))?;
    meta.write_all(&serde_json::to_vec_pretty(&receipt)?)?;
    meta.sync_all()?;
    drop(meta);
    load(temp.path(), &report.fingerprint)?;
    ensure!(
        temp.path().canonicalize()?.parent() == Some(folder.canonicalize()?.as_path())
            && location.parent() == Some(folder)
            && !location.try_exists()?,
        "Invalid backup location"
    );
    fs::rename(temp.path(), location)?;
    Ok(())
}
fn load(location: &Path, id: &str) -> Result<(Receipt, Connection)> {
    checked(location)?;
    let meta = location.join(MANIFEST);
    checked(&meta)?;
    ensure!(
        meta.metadata()?.len() < 8_000_000,
        "Oversized backup receipt"
    );
    let r: Receipt = serde_json::from_slice(&fs::read(meta)?)?;
    let data = location.join(DATA);
    ensure!(
        r.report.fingerprint == id && digest(&data)? == r.data_hash,
        "Backup fingerprint mismatch"
    );
    if let Some(hash) = &r.catalog_hash {
        ensure!(
            digest(&location.join(CATALOG))? == *hash,
            "Catalog backup fingerprint mismatch"
        )
    }
    for file in [DATA, CATALOG] {
        for suffix in ["-wal", "-journal", "-shm"] {
            ensure!(
                !location.join(format!("{file}{suffix}")).try_exists()?,
                "Backup has unexpected SQLite sidecars"
            )
        }
    }
    let db = normalized(&data)?;
    ensure!(
        db.pragma_query_value(None, "application_id", |r| r.get::<_, i32>(0))?
            == storage::APPLICATION_ID
            && db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? == r.schema,
        "Unsupported backup schema"
    );
    Ok((r, db))
}
fn move_rows(from: &Connection, to: &Connection, table: &str, expected: usize) -> Result<()> {
    // All identifiers come from the compiled allowlist. Transferred values
    // are always bound parameters. No legacy DDL executes in this database.
    let mut select = from.prepare(&format!("SELECT * FROM {table}"))?;
    let n = select.column_count();
    let placeholders = vec!["?"; n].join(",");
    let mut sql = format!("INSERT INTO {table} VALUES({placeholders})");
    if table == "leagues" {
        sql.push_str(
            " ON CONFLICT(league) DO UPDATE SET last_used=max(last_used,excluded.last_used)",
        )
    }
    let mut insert = to.prepare(&sql)?;
    let mut rows = select.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let fields = (0..n)
            .map(|i| row.get::<_, rusqlite::types::Value>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        insert.execute(rusqlite::params_from_iter(fields)).with_context(||format!("Could not preserve a row in {table}. Choose a separate empty destination if IDs overlap."))?;
        count += 1;
    }
    ensure!(count == expected, "Backup row count mismatch in {table}");
    Ok(())
}
fn install_catalog(location: &Path, home: &Path, receipt: &Receipt) -> Result<&'static str> {
    let Some(hash) = &receipt.catalog_hash else {
        return Ok("absent");
    };
    let target = catalog::path(home);
    if target.try_exists()? {
        return Ok(if digest(&target)? == *hash {
            "restored"
        } else {
            "preserved existing index"
        });
    }
    let mut out = tempfile::NamedTempFile::new_in(target.parent().unwrap())?;
    std::io::copy(&mut File::open(location.join(CATALOG))?, out.as_file_mut())?;
    out.as_file().sync_all()?;
    ensure!(digest(out.path())? == *hash, "Incomplete catalog copy");
    verify(&normalized(out.path())?)?;
    out.persist_noclobber(target)?;
    Ok("restored")
}
pub(super) fn restore(
    home: &Path,
    id: &str,
    staged: Option<(&Path, &Report)>,
    hook: impl Fn(&str) -> Result<()>,
) -> Result<Value> {
    ensure!(digest_id(id), "Invalid backup fingerprint");
    let folder = parent(home, true)?;
    let lock = folder.join("migration.lock");
    if fs::symlink_metadata(&lock).is_ok() {
        checked(&lock)?
    }
    let guard = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    fs2::FileExt::try_lock_exclusive(&guard).context("Another migration is active")?;
    let location = folder.join(id);
    if !location.try_exists()? {
        let (local, report) = staged
            .context("No matching verified backup. Repeat the original preview or import.")?;
        save(&folder, &location, local, report)?;
    }
    let (receipt, backup) = load(&location, id)?;
    hook("backed_up")?;
    let target = storage::database(home);
    if target.try_exists()? {
        checked(&target)?
    }
    let mut dest = storage::open(home, true)?;
    let tx = dest.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous: Option<String> = tx
        .query_row(
            "SELECT receipt FROM migration_runs WHERE fingerprint=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let mode = if let Some(value) = previous {
        let applied: Receipt = serde_json::from_str(&value)?;
        ensure!(
            applied.data_hash == receipt.data_hash && applied.catalog_hash == receipt.catalog_hash,
            "Backup does not match applied migration"
        );
        "already applied"
    } else {
        ensure!(
            tx.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? == receipt.schema,
            "Backup and destination versions differ"
        );
        for table in TABLES {
            let expected = *receipt
                .report
                .converted
                .get(*table)
                .context("Missing row count in receipt")?;
            move_rows(&backup, &tx, table, expected)?;
            hook(table)?;
        }
        let mut counters = backup.prepare("SELECT name,seq FROM sqlite_sequence")?;
        let mut rows = counters.query([])?;
        while let Some(row) = rows.next()? {
            let table: String = row.get(0)?;
            ensure!(TABLES.contains(&table.as_str()), "Unknown sequence counter");
            sequence(&tx, &table, row.get(1)?)?;
        }
        tx.execute(
            "INSERT INTO migration_runs VALUES(?,?,?)",
            params![id, storage::now(), serde_json::to_string(&receipt)?],
        )?;
        super::undo::validate_receipts(&tx)?;
        verify(&tx)?;
        "applied"
    };
    tx.commit()?;
    hook("committed")?;
    let catalog = install_catalog(&location, home, &receipt)?;
    Ok(
        json!({"mode":mode,"backup_verified":true,"report":receipt.report,"sha256":receipt.data_hash,"catalog":catalog}),
    )
}

pub(super) fn sequence(tx: &Connection, name: &str, last: i64) -> Result<()> {
    ensure!((0..i64::MAX).contains(&last), "Invalid sequence counter");
    if last > 0
        && tx.execute(
            "UPDATE sqlite_sequence SET seq=max(seq,?) WHERE name=?",
            params![last, name],
        )? == 0
    {
        tx.execute(
            "INSERT INTO sqlite_sequence(name,seq) VALUES(?,?)",
            params![name, last],
        )?;
    }
    Ok(())
}
