//! Explicit migration from the local Python assistant. Preview is a full
//! dry run in temporary storage. Only the normalized, validated result is
//! backed up and replayed. Never open an original through SQLite.
mod characters;
mod destination;
mod inventory;
mod market;
mod source;
pub(crate) mod undo;
use crate::{storage, trade};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Report {
    pub fingerprint: String,
    pub wal_bytes: u64,
    pub counts: BTreeMap<String, usize>,
    pub converted: BTreeMap<String, usize>,
    pub companions: usize,
    pub warnings: Vec<String>,
    pub leagues: Vec<String>,
}
impl Report {
    fn contains(&self, table: &str) -> bool {
        self.counts.contains_key(table)
    }
    fn count(&mut self, kind: &str) {
        *self.converted.entry(kind.to_owned()).or_default() += 1
    }
    fn warn(&mut self, text: &str) {
        if !self.warnings.iter().any(|v| v == text) {
            self.warnings.push(text.into())
        }
    }
}
#[derive(clap::Args, Debug)]
#[command(group=clap::ArgGroup::new("migration").required(true).args(["from","resume","status"]))]
pub struct Command {
    /// Directory containing the legacy assistant.sqlite3 and companion files.
    #[arg(long)]
    pub from: Option<PathBuf>,
    /// Fingerprint of a previously verified local backup.
    #[arg(long, requires = "apply")]
    pub resume: Option<String>,
    #[arg(long, conflicts_with = "apply")]
    pub status: bool,
    /// Explicitly import after validating a restorable backup. Default is preview.
    #[arg(long)]
    pub apply: bool,
    /// Refuse to apply if the source differs from this preview.
    #[arg(long,requires_all=["apply","from"])]
    pub expected: Option<String>,
}
fn checked(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink(),
        "Migration does not follow links"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Migration does not follow reparse points"
        );
    }
    Ok(())
}
fn resolved(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut missing = Vec::new();
    let mut existing = absolute.as_path();
    while !existing.try_exists()? {
        ensure!(
            fs::symlink_metadata(existing).is_err(),
            "Invalid migration path"
        );
        missing.push(existing.file_name().context("Missing directory")?);
        existing = existing.parent().context("Missing parent")?;
    }
    for ancestor in existing.ancestors() {
        checked(ancestor)?;
    }
    #[cfg(windows)]
    for part in absolute.components() {
        if let std::path::Component::Normal(name) = part {
            let text = name.to_string_lossy();
            ensure!(
                !text.contains(':') && !text.ends_with(['.', ' ']),
                "Invalid Windows migration path"
            );
        }
    }
    let mut path = existing.canonicalize()?;
    for part in missing.into_iter().rev() {
        path.push(part)
    }
    Ok(path)
}
fn verify(db: &Connection) -> Result<()> {
    let result: String = db.pragma_query_value(None, "quick_check", |r| r.get(0))?;
    ensure!(result == "ok", "SQLite consistency check failed");
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "Broken database references"
    );
    Ok(())
}
fn string<'a>(row: &'a Value, key: &str) -> Result<&'a str> {
    row.get(key)
        .and_then(|v| v.as_str())
        .with_context(|| format!("Missing {key} in a legacy record"))
}
fn number(v: &Value) -> Result<f64> {
    let n = if let Some(s) = v.as_str() {
        s.parse::<f64>()?
    } else {
        v.as_f64().context("Expected a numeric observation")?
    };
    ensure!(n.is_finite(), "Invalid legacy number");
    Ok(n)
}
fn stamp(value: &Value) -> Result<i64> {
    storage::parse_time(value.as_str().context("Missing legacy timestamp")?)
}
fn label(v: &str) -> Result<&str> {
    ensure!(
        !protected_string(v)
            && !v.trim().is_empty()
            && v.len() <= 256
            && !v.chars().any(char::is_control),
        "Invalid label"
    );
    Ok(v)
}
fn source_label(source: &str) -> &str {
    match source {
        "manual" | "currency" | "text" | "file" | "screenshot" | "rune" | "purchase"
        | "history" | "image" | "clipboard" | "stash" | "trade" | "loot" => source,
        _ => "legacy",
    }
}
fn restricted(key: &str) -> bool {
    let text = key.to_ascii_lowercase().replace(['-', '_', ' '], "");
    [
        "token",
        "secret",
        "password",
        "auth",
        "cookie",
        "credential",
        "poesessid",
        "accountid",
        "accountname",
        "accountcharacterid",
        "authorization",
        "sourcepath",
        "executable",
        "appsettings",
        "apikey",
        "settingspath",
        "clientid",
        "callback",
        "regkey",
        "codeverifier",
        "portableapp",
        "lastaccounthash",
        "sessionid",
    ]
    .iter()
    .any(|v| text.contains(v))
}
fn protected_string(v: &str) -> bool {
    // Includes header values buried in free-form notes or stringified JSON.
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?ix)
           (?:^|[\r\n"']|header\s+)bearer\s+\S |
           \bbearer\s+[a-z0-9._~+/=-]{8,} |
           \b(?:poesessid|(?:access|refresh|account|session|id)?[-_\s]*token|client[-_\s]*secret|
               authorization|code[-_\s]*verifier|api[-_\s]*key|(?:set[-_\s]*)?cookie|password|
               session[-_\s]*id|last[-_\s]*account[-_\s]*hash)
               [\\'" \t]*[=:] |
           \b[a-z]:[\\/] | \\\\[^\\/\s]+\\ | /(?:Users|home)/[^/\s]+/
        "#,
        )
        .expect("static migration privacy expression")
    });
    PRIVATE.is_match(v)
}
/// Refuse the whole preview if a key, item or other identity-bearing field
/// still contains a private marker. Silently editing these breaks references.
fn audit_fields(db: &Connection, tables: &[&str]) -> Result<()> {
    for table in tables {
        let mut query = db.prepare(&format!("SELECT * FROM {table}"))?;
        let n = query.column_count();
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            for i in 0..n {
                if let rusqlite::types::ValueRef::Text(s) = row.get_ref(i)? {
                    ensure!(
                        !protected_string(std::str::from_utf8(s)?),
                        "Private information found in a required {table} field. Nothing imported."
                    );
                }
            }
        }
    }
    Ok(())
}
fn scrub(value: &mut Value) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(scrub),
        Value::Object(map) => {
            map.retain(|k, _| !restricted(k) && !protected_string(k));
            map.values_mut().for_each(scrub);
        }
        Value::String(s) if protected_string(s) => s.clear(),
        _ => (),
    }
}
fn record(db: &Connection, kind: &str, id: &Value, mut data: Value) -> Result<()> {
    scrub(&mut data);
    db.execute(
        "INSERT INTO legacy_records(kind,identity,data) VALUES(?,?,?)",
        params![kind, id.to_string(), data.to_string()],
    )?;
    Ok(())
}
fn touch(db: &Connection, l: &str, t: i64) -> Result<()> {
    storage::touch(db, trade::league(l)?, t)
}
pub(crate) fn normalized(file: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA temp_store=MEMORY;")?;
    verify(&db)?;
    Ok(db)
}
impl Command {
    pub fn run(&self, home: &Path) -> Result<Value> {
        self.process(home, |_| Ok(()))
    }
    fn process(&self, home: &Path, hook: impl Fn(&str) -> Result<()>) -> Result<Value> {
        let dest = resolved(home)?;
        if self.status {
            return destination::status(home);
        }
        if let Some(id) = &self.resume {
            ensure!(
                self.apply && source::digest_id(id),
                "Use --apply with the verified backup fingerprint"
            );
            return destination::restore(home, id, None, hook);
        }
        let root = self
            .from
            .as_deref()
            .context("Choose a legacy data directory")?;
        let source_root = resolved(root)?;
        ensure!(
            !dest.starts_with(&source_root) && !source_root.starts_with(&dest),
            "Use a separate, non-nested data home"
        );
        let temp = resolved(&std::env::temp_dir())?;
        ensure!(
            !temp.starts_with(&source_root),
            "Source must be separate from temporary storage"
        );
        let mut copy = source::Snapshot::capture(root)?;
        let report = &mut copy.report;
        ensure!(
            self.expected
                .as_ref()
                .is_none_or(|v| v == &report.fingerprint),
            "Source changed after preview. Run the preview again."
        );
        let local = copy.dir.path().join("normalized");
        let db_path = storage::database(&local);
        let mut db = storage::open(&local, true)?;
        let tx = db.transaction()?;
        characters::convert(&copy.db, &tx, report)?;
        market::companions(copy.dir.path(), &copy.companions, &tx, report)?;
        inventory::convert(&copy.db, &tx, report)?;
        market::convert(&copy.db, &tx, report)?;
        if report.contains("catalog") {
            market::catalog(&copy.db, &local, report)?
        }
        audit_fields(&tx, destination::TABLES)?;
        verify(&tx)?;
        report.leagues = storage::leagues(&tx)?;
        for name in destination::TABLES {
            let n = tx
                .query_row(&format!("SELECT count(*) FROM {name}"), [], |r| {
                    r.get::<_, i64>(0)
                })?
                .try_into()?;
            report.converted.insert((*name).into(), n);
        }
        tx.commit()?;
        drop(db);
        verify(&normalized(&db_path)?)?;
        if !self.apply {
            return Ok(json!({"mode":"preview","writes":false,"report":report}));
        }
        destination::restore(home, &report.fingerprint, Some((&local, report)), hook)
    }
}

#[cfg(test)]
mod tests;
