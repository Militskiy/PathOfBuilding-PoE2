//! A key identifies the exact reviewed query. A second index preserves the
//! original variant even after the corresponding provider row is replaced.
use super::{Evidence, Observation, samples};
use crate::{
    item::Item,
    trade::{
        self,
        filters::{self, Search},
    },
};
use anyhow::Result;
use rusqlite::{Connection, params};

pub(crate) struct Identity {
    pub name: String,
    pub base: String,
    pub variant: String,
    pub corrupted: Option<bool>,
}
impl Identity {
    pub fn search(&self, league: &str) -> Result<Search> {
        filters::unique(
            league,
            &self.name,
            &self.base,
            &self.variant,
            self.corrupted,
        )
    }
    fn save(&self, db: &Connection, sample: &Observation, individual: bool) -> Result<()> {
        db.execute(
            "INSERT OR IGNORE INTO unique_reviews VALUES(?,?,?,?,?,?,?)",
            params![
                sample.league,
                sample.key,
                self.name,
                self.base,
                self.variant,
                self.corrupted,
                individual
            ],
        )?;
        Ok(())
    }
}
pub(super) fn index(db: &Connection, sample: &Observation) -> Result<()> {
    if sample.broader {
        return Ok(());
    }
    let league = &sample.league;
    let q = trade::buyout(&sample.url, league)?;
    if q["filters"]["type_filters"]["filters"]["rarity"]["option"] != "unique" {
        return Ok(());
    }
    let Some(name) = q["name"].as_str() else {
        return Ok(());
    };
    let foul = if q["filters"]["misc_filters"]["filters"]["foulborn_item"]["option"] == "true" {
        format!("Foulborn {name}")
    } else {
        name.to_string()
    };
    // A name-only catalog query must never be treated as a specific item.
    let Some(base) = q["type"].as_str() else {
        let id = Identity {
            name: foul,
            base: String::new(),
            variant: String::new(),
            corrupted: None,
        };
        if id.search(league)?.key == sample.key {
            id.save(db, sample, false)?;
        }
        return Ok(());
    };
    let Some(corrupted) = q["filters"]["misc_filters"]["filters"]["corrupted"]["option"]
        .as_str()
        .and_then(|v| v.parse::<bool>().ok())
    else {
        return Ok(());
    };
    // Search signatures include roll text that a URL cannot recover. Match
    // individual items only against the actual saved drop.
    let mut stmt = db.prepare_cached(
        "SELECT details FROM drops WHERE league=? AND rarity='Unique' AND name IN (?,?) AND base=?",
    )?;
    let mut drops = stmt.query(params![league, name, foul, base])?;
    while let Some(row) = drops.next()? {
        let drop: crate::loot::Drop = serde_json::from_str(&row.get::<_, String>(0)?)?;
        if let Some(item) = drop.item
            && let Some(variant) = &item.variant
            && item.corrupted() == corrupted
            && filters::loot(league, &item, true)?.is_some_and(|s| s.key == sample.key)
        {
            return Identity {
                name: item.name,
                base: item.base,
                variant: variant.clone(),
                corrupted: Some(corrupted),
            }
            .save(db, sample, true);
        }
    }
    // A current or previously reviewed provider identity can corroborate an
    // exact market key. Never infer a variant from the name alone.
    let mut stmt=db.prepare_cached(
        "SELECT name,variant FROM unique_rows WHERE league=?1 AND name IN (?2,?3) AND base=?4 AND corrupted=?5
         UNION SELECT name,variant FROM unique_reviews WHERE league=?1 AND name IN (?2,?3) AND base=?4 AND corrupted=?5
         UNION SELECT ?3,'default'")?;
    let mut keys = stmt.query(params![league, name, foul, base, corrupted])?;
    while let Some(r) = keys.next()? {
        let id = Identity {
            name: r.get(0)?,
            base: base.into(),
            variant: r.get(1)?,
            corrupted: Some(corrupted),
        };
        if id.search(league)?.key == sample.key {
            return id.save(db, sample, false);
        }
    }
    Ok(())
}
pub(super) fn ambiguous(db: &Connection, league: &str, item: &Item) -> Result<bool> {
    if item.variant.as_deref() != Some("default")
        || item.raw.lines().any(|l| l.starts_with("Variant: "))
    {
        return Ok(false);
    }
    let count:i64=db.query_row(
        "SELECT count(*) FROM (
            SELECT variant FROM unique_rows WHERE league=?1 AND name=?2 AND base=?3 AND corrupted=?4
            UNION SELECT variant FROM unique_reviews WHERE league=?1 AND name=?2 AND base=?3 AND corrupted=?4
        )",params![league,item.name,item.base,item.corrupted()],|r|r.get(0))?;
    Ok(count > 1)
}
pub(super) fn market_asks(
    db: &Connection,
    league: &str,
    item: &Item,
    at: i64,
) -> Result<Vec<Evidence>> {
    let Some(variant) = &item.variant else {
        return Ok(vec![]);
    };
    let mut stmt=db.prepare_cached(
        "SELECT search_key FROM unique_reviews WHERE league=? AND name=? AND base=? AND variant=? AND corrupted=? AND individual=0")?;
    let mut rows = stmt.query(params![
        league,
        item.name,
        item.base,
        variant,
        item.corrupted()
    ])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        for mut ask in samples(db, league, &row.get::<_, String>(0)?, at)? {
            if ask.broader || ask.scope != "matching" || ask.bands.is_empty() {
                continue;
            }
            // Identity is corroborated, rolls are not. Never grant a standout from this source.
            ask.estimate = true;
            ask.confidence = "low".into();
            ask.source = "unique_asks".into();
            ask.scope = "unique_variant".into();
            result.push(ask)
        }
    }
    Ok(result)
}
pub(crate) fn list(
    db: &Connection,
    league: &str,
    at: i64,
) -> Result<Vec<(Identity, Search, Evidence)>> {
    let mut stmt=db.prepare(
        "SELECT name,base,variant,corrupted,search_key,individual FROM unique_reviews WHERE league=? ORDER BY name,search_key")?;
    let mut rows = stmt.query([league])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let id = Identity {
            name: row.get(0)?,
            base: row.get(1)?,
            variant: row.get(2)?,
            corrupted: row.get(3)?,
        };
        let key: String = row.get(4)?;
        let individual: bool = row.get(5)?;
        if let Some(mut sample) = samples(db, league, &key, at)?
            .into_iter()
            .find(|e| !e.broader)
        {
            let search = if individual {
                sample.source = "drop_asks".into();
                Search {
                    key,
                    url: sample.url.clone().unwrap_or_default(),
                    broader_url: None,
                    exact_url: None,
                    exact_key: None,
                    base_key: None,
                    engine: None,
                }
            } else {
                id.search(league)?
            };
            result.push((id, search, sample))
        }
    }
    Ok(result)
}
