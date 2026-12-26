//! Isolated, versioned data root. No legacy discovery or writes during a preview.
use crate::{
    score::{self, Edits, Rules},
    trade,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const APPLICATION_ID: i32 = 0x504f4232;
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("builds.sql"),
    include_str!("market.sql"),
    include_str!("stash.sql"),
    include_str!("profiles.sql"),
    include_str!("plans.sql"),
    include_str!("migration.sql"),
    include_str!("confirmations.sql"),
];
pub fn default_home() -> Result<PathBuf> {
    // The existing profile path also forms part of the Windows credential target.
    Ok(PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .context("Choose a PoE2 Optimizer data folder with --home")?,
    )
    .join("PoB2-optimizer"))
}
pub fn database(home: &Path) -> PathBuf {
    home.join("v1").join("optimizer.sqlite3")
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
pub fn timestamp(at: i64) -> String {
    chrono::DateTime::from_timestamp(at, 0)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_else(|| "unknown".into())
}
pub fn parse_time(s: &str) -> Result<i64> {
    Ok(chrono::DateTime::parse_from_rfc3339(s)
        .context("Use an ISO timestamp with time zone")?
        .timestamp())
}
pub fn age(seconds: i64) -> String {
    match seconds {
        ..0 => "future".to_owned(),
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}
fn initialize(db: &mut Connection, write: bool) -> Result<()> {
    use caseless::Caseless;
    db.create_collation("STASH_CASE", |a, b| {
        a.chars()
            .default_case_fold()
            .cmp(b.chars().default_case_fold())
    })?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
    )?;
    let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let id: i32 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
    ensure!(
        version <= MIGRATIONS.len() as u32,
        "This database requires a newer version of PoE2 Optimizer"
    );
    ensure!(
        id == APPLICATION_ID
            || id == 0
                && version == 0
                && db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r
                    .get::<_, i64>(0))?
                    == 0,
        "Unexpected database. Choose a separate PoE2 Optimizer data folder"
    );
    if version < MIGRATIONS.len() as u32 {
        ensure!(
            write,
            "Open this home in normal mode once to update local storage"
        );
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: u32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            current <= MIGRATIONS.len() as u32,
            "This database requires a newer version of PoE2 Optimizer"
        );
        for sql in &MIGRATIONS[current as usize..] {
            tx.execute_batch(sql)?
        }
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
        tx.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
        tx.commit()?;
    }
    Ok(())
}
pub fn open(home: &Path, write: bool) -> Result<Connection> {
    let file = database(home);
    let transient = !write && !file.try_exists()?;
    let mut conn = if transient {
        Connection::open_in_memory()?
    } else if write {
        std::fs::create_dir_all(file.parent().unwrap())?;
        Connection::open(&file)?
    } else {
        Connection::open_with_flags(
            &file,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?
    };
    // A read-only preview of an older assistant home must not migrate the
    // player's file. Upgrade a transactionally consistent private copy instead.
    if !write
        && !transient
        && conn.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))?
            < MIGRATIONS.len() as u32
    {
        let mut memory = Connection::open_in_memory()?;
        let backup = rusqlite::backup::Backup::new(&conn, &mut memory)?;
        ensure!(
            matches!(backup.step(-1)?, rusqlite::backup::StepResult::Done),
            "Storage is busy. Retry when the other writer finishes."
        );
        drop(backup);
        initialize(&mut memory, true)?;
        conn = memory;
    }
    initialize(&mut conn, write || transient)?;
    if !write {
        conn.pragma_update(None, "query_only", true)?;
    }
    Ok(conn)
}
pub fn load<T: DeserializeOwned>(db: &Connection, name: &str) -> Result<Option<T>> {
    let data: Option<String> = db
        .query_row("SELECT body FROM preferences WHERE name=?1", [name], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(data.as_deref().map(serde_json::from_str).transpose()?)
}
pub fn save(db: &Connection, name: &str, value: &impl Serialize) -> Result<()> {
    db.execute("INSERT INTO preferences(name,body) VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET body=excluded.body",params![name,serde_json::to_string(value)?])?;
    Ok(())
}
pub fn leagues(db: &Connection) -> Result<Vec<String>> {
    Ok(db
        .prepare("SELECT league FROM leagues ORDER BY last_used DESC,league")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn resolve(db: &Connection, name: Option<&str>) -> Result<String> {
    if let Some(name) = name {
        return Ok(trade::league(name)?.to_owned());
    }
    let choices: Vec<_> = leagues(db)?.into_iter().filter(|l| l != "Demo").collect();
    if let [name] = choices.as_slice() {
        return Ok(trade::league(name)?.to_owned());
    }
    bail!("Select a league before checking drops")
}
pub fn touch(db: &Connection, name: &str, at: i64) -> Result<()> {
    db.execute("INSERT INTO leagues(league,last_used) VALUES(?,?) ON CONFLICT(league) DO UPDATE SET last_used=max(last_used,excluded.last_used)",params![trade::league(name)?,at])?;
    Ok(())
}
pub fn rules(db: &Connection) -> Result<Rules> {
    score::apply(&load::<Edits>(db, "loot-rules")?.unwrap_or_default())
}
pub fn edit_rules(db: &mut Connection, kind: &str, changes: score::Edit) -> Result<Rules> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut edits = load::<Edits>(&tx, "loot-rules")?.unwrap_or_default();
    let current = edits.entry(kind.into()).or_default();
    current.dump_below = changes.dump_below.or(current.dump_below);
    current.keep = changes.keep.or(current.keep);
    current.stats.extend(changes.stats);
    let rules = score::apply(&edits)?;
    save(&tx, "loot-rules", &edits)?;
    tx.commit()?;
    Ok(rules)
}
