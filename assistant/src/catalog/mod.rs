//! Separate, replaceable, read-only game catalog. The player database never
//! imports untrusted SQL or mounts a downloaded database.
mod index;
use crate::pack::read_bounded;
use anyhow::{Context, Result, ensure};
pub use index::{download, index};
use regex::Regex;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub fn path(home: &Path) -> PathBuf {
    let fallback = home.join("v1").join("catalog.recovered.sqlite3");
    if fallback.exists() {
        fallback
    } else {
        home.join("v1").join("catalog.sqlite3")
    }
}
pub fn open(home: &Path) -> Result<Option<Connection>> {
    let mut file = path(home);
    if !file.try_exists()? {
        file = std::env::current_exe()?.with_file_name("catalog.sqlite3");
        if !file.try_exists()? {
            return Ok(None);
        }
    }
    Ok(Some(read(&file).context(
        "Unreadable catalog. Get data on Crafting Bases to build a separate replacement.",
    )?))
}
fn read(file: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA temp_store=MEMORY;")?;
    let id: i32 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let v: i32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    ensure!(
        id == 1347371570 && v == 1,
        "Unknown catalog format. Refresh the game catalog."
    );
    Ok(db)
}
pub fn require(home: &Path) -> Result<Connection> {
    open(home)?.context("No game catalog yet. Use catalog refresh or catalog index PATH.")
}
/// Consulted for high-level bases and affix opportunities. A broken or
/// missing optional index cannot block a loot check.
pub(crate) struct LootIndex<'a> {
    home: &'a Path,
    source: std::cell::OnceCell<Result<Option<Connection>>>,
}
impl<'a> LootIndex<'a> {
    pub fn new(home: &'a Path) -> Self {
        Self {
            home,
            source: std::cell::OnceCell::new(),
        }
    }
    pub fn connection(&self) -> Result<Option<&Connection>> {
        let source = self.source.get_or_init(|| open(self.home));
        source
            .as_ref()
            .map(Option::as_ref)
            .map_err(|e| anyhow::anyhow!("{e}"))
    }
    pub fn find(&self, name: &str) -> Result<Option<u32>> {
        let Some(db) = self.connection()? else {
            return Ok(None);
        };
        let level = db
            .prepare_cached("SELECT min(drop_level) FROM craftable WHERE name=? COLLATE NOCASE")?
            .query_row([name], |r| r.get(0))?;
        Ok(level)
    }
}
pub fn plain(text: &str) -> String {
    static LINKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[(?:[^|\]]+\|)?([^\]]+)\]").unwrap());
    LINKS.replace_all(text, "$1").into_owned()
}

pub fn summary(db: &Connection) -> Result<Value> {
    let mut stats = json!({});
    let mut s = db.prepare("SELECT kind,count(*) FROM records GROUP BY kind")?;
    let mut rows = s.query([])?;
    while let Some(row) = rows.next()? {
        stats[row.get::<_, String>(0)?] = json!(row.get::<_, u32>(1)?)
    }
    let metadata: String =
        db.query_row("SELECT data FROM records WHERE kind='source'", [], |r| {
            r.get(0)
        })?;
    stats["source"] = serde_json::from_str(&metadata)?;
    for (name, sql) in [
        ("craftable", "SELECT count(*) FROM craftable"),
        ("affixes", "SELECT count(*) FROM affixes"),
    ] {
        stats[name] = json!(db.query_row(sql, [], |r| r.get::<_, u32>(0))?);
    }
    Ok(stats)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub key: String,
    pub name: String,
    pub record: Value,
}
pub fn lookup(db: &Connection, kind: &str, query: &str, limit: usize) -> Result<Vec<Record>> {
    ensure!(
        matches!(
            kind,
            "base" | "modifier" | "stat" | "skills" | "uniques" | "augments"
        ) && (1..=5000).contains(&limit),
        "Choose a catalog type and limit from 1 to 5000"
    );
    let mut q=db.prepare("SELECT id,name,data FROM records WHERE kind=?1 AND
        (instr(lower(name),lower(?2)) OR instr(lower(id),lower(?2))) ORDER BY name=?2 DESC,length(name),id LIMIT ?3")?;
    let mut rows = q.query(params![kind, query, limit as i64])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        result.push(Record {
            key: row.get(0)?,
            name: row.get(1)?,
            record: serde_json::from_str(&row.get::<_, String>(2)?)?,
        })
    }
    Ok(result)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Base {
    pub name: String,
    pub item_class: String,
    pub drop_level: u32,
}
pub fn bases(db: &Connection) -> Result<Vec<Base>> {
    let mut q = db.prepare(
        "SELECT name,class,drop_level FROM craftable WHERE drop_level<=100 ORDER BY name,class",
    )?;
    Ok(q.query_map([], |r| {
        Ok(Base {
            name: r.get(0)?,
            item_class: r.get(1)?,
            drop_level: r.get(2)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}
/// Check complete word sequences against the name index. Loading all base
/// records for each Magic item would put catalog browsing on the drop path.
pub(crate) fn magic_base(db: &Connection, name: &str) -> Result<Option<String>> {
    let words = name.split_whitespace().collect::<Vec<_>>();
    if words.is_empty() || words.len() > 32 {
        return Ok(None);
    }
    let mut candidates = Vec::new();
    for i in 0..words.len() {
        for j in i + 1..=words.len() {
            candidates.push(words[i..j].join(" "));
        }
    }
    let params = std::iter::repeat_n("?", candidates.len())
        .collect::<Vec<_>>()
        .join(",");
    let mut q=db.prepare_cached(&format!("SELECT DISTINCT r.name FROM records r JOIN pools p ON p.base=r.id
        WHERE r.kind='base' AND r.name IN ({params}) AND coalesce(json_extract(r.data,'$.release_state'),'released')='released'
        ORDER BY length(r.name) DESC, r.name LIMIT 2"))?;
    let result = q
        .query_map(rusqlite::params_from_iter(candidates), |r| {
            r.get::<_, String>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        !matches!(result.as_slice(), [a,b] if a.chars().count()==b.chars().count()),
        "Ambiguous Magic base"
    );
    Ok(result.into_iter().next())
}
pub fn uniques(db: &Connection) -> Result<Vec<(String, String)>> {
    let mut q = db.prepare(
        "SELECT name,coalesce(json_extract(data,'$.item_class'),'') FROM records
        WHERE kind='uniques' AND name!='' GROUP BY name ORDER BY name",
    )?;
    Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn currency_names(db: &Connection) -> Result<BTreeMap<String, String>> {
    let mut q=db.prepare("SELECT id,name FROM records WHERE kind='base' AND name!=''
        AND coalesce(json_extract(data,'$.release_state'),'released')='released' AND
        json_extract(data,'$.item_class') IN ('StackableCurrency','Currency','Omen','SoulCore','Breachstone','MapFragment',
        'Incubator','IncubatorStackable','UncutGem','UncutSkillGem','UncutSupportGem','UncutSpiritGem','ExpeditionLogbook','Catalyst','Essence','DeliriumOrb')")?;
    Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn by_id(db: &Connection, kind: &str, id: &str) -> Result<Option<Value>> {
    let raw: Option<String> = db
        .query_row(
            "SELECT data FROM records WHERE kind=? AND id=?",
            params![kind, id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Affix {
    pub kind: String,
    pub family: String,
    pub id: String,
    pub level: u32,
    pub tier_index: u32,
    pub effect: String,
    pub groups: Vec<String>,
}
pub fn pool(db: &Connection, base: &str, level: Option<u32>) -> Result<Vec<Affix>> {
    let mut q=db.prepare("SELECT DISTINCT p.pool FROM pools p JOIN records r ON r.id=p.base WHERE r.kind='base' AND r.name=?")?;
    let pools: Vec<u32> = q
        .query_map([base], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let [pool] = pools.as_slice() else {
        anyhow::bail!("Unknown or ambiguous base. Supply an exact base name.")
    };
    let mut q=db.prepare("SELECT a.kind,a.family,a.id,a.level,a.tier,coalesce(json_extract(r.data,'$.text'),''),
        json_extract(r.data,'$.groups') FROM affixes a JOIN records r ON r.kind='modifier' AND a.id=r.id
        WHERE pool=? AND level<=? ORDER BY a.kind,a.family,a.level,a.id")?;
    let mut result = vec![];
    let mut rows = q.query(params![pool, level.unwrap_or(999)])?;
    while let Some(r) = rows.next()? {
        result.push(Affix {
            kind: r.get(0)?,
            family: r.get(1)?,
            id: r.get(2)?,
            level: r.get(3)?,
            tier_index: r.get(4)?,
            effect: plain(&r.get::<_, String>(5)?),
            groups: serde_json::from_str(&r.get::<_, String>(6)?)?,
        })
    }
    Ok(result)
}
