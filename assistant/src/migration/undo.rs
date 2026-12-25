//! The old Undo captured manual reports as well as the imported build.
//! Rehearse their conversion under a savepoint. Keep only the normalized
//! native rows so a future Undo never has to interpret old application state.
use super::{characters, record};
use crate::snapshots::{self, Body};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

const TABLES: &[(&str, &str)] = &[
    (
        "manual_items",
        "item_set,slot,raw,previous,reported,source,receipt,confirmed",
    ),
    ("level_reports", "level,reported,confirmed,conflict"),
    ("profiles", "settings,notes"),
    ("socket_versions", "fingerprint,replacement,stamp"),
];
// Column 6 of the archived manual item is the receipt, as selected above.
// Check both forms because the rehearsed rows are rolled back before the
// purchase table is populated, and ownership can change before restore.
pub(super) fn validate_receipts(db: &Connection) -> Result<()> {
    let bad=db.prepare("WITH refs(league,name,receipt) AS (
          SELECT league,name,receipt FROM manual_items
          UNION ALL
          SELECT json_extract(l.identity,'$[0]'),json_extract(l.identity,'$[1]'),json_extract(m.value,'$[6]')
          FROM legacy_records AS l JOIN json_each(l.data,'$.manual_items') AS m WHERE l.kind='undo_edits'
        ) SELECT 1 FROM refs r LEFT JOIN purchases p ON p.id=r.receipt AND p.league=r.league AND p.name=r.name
        WHERE r.receipt IS NOT NULL AND p.id IS NULL")?.exists([])?;
    ensure!(
        !bad,
        "An equipment report or Undo refers to an absent receipt or another character's receipt"
    );
    Ok(())
}
fn clear(db: &Connection, l: &str, n: &str) -> Result<()> {
    for (table, _) in TABLES {
        db.execute(
            &format!("DELETE FROM {table} WHERE league=? AND name=?"),
            [l, n],
        )?;
    }
    Ok(())
}
pub(super) fn rehearse(
    db: &Connection,
    l: &str,
    n: &str,
    prior: &Body,
    previous: &Value,
    synced: i64,
) -> Result<()> {
    db.execute_batch("SAVEPOINT old_reports")?;
    clear(db, l, n)?;
    db.execute(
        "UPDATE builds SET body=?,synced=? WHERE league=? AND name=?",
        params![serde_json::to_string(prior)?, synced, l, n],
    )?;
    characters::reports(db, previous, prior, l, n, synced)?;
    let mut rows = json!({});
    for (table, columns) in TABLES {
        let text:String=db.query_row(&format!("SELECT json_group_array(json_array({columns})) FROM {table} WHERE league=? AND name=?"),[l,n],|r|r.get(0))?;
        rows[*table] = serde_json::from_str(&text)?;
    }
    let key = format!("passive-names/{}", crate::item::hash(&prior.digest));
    let labels: Option<Value> = crate::storage::load(db, &key)?;
    db.execute_batch("ROLLBACK TO old_reports; RELEASE old_reports;")?;
    if let Some(labels) = labels {
        crate::storage::save(db, &key, &labels)?;
    }
    record(db, "undo_edits", &json!([l, n]), rows)
}
pub(crate) fn restore(db: &Connection, l: &str, n: &str, revision: i64) -> Result<bool> {
    // Native sync starts a new revision and its Undo has different rules.
    if revision != 1 {
        return Ok(false);
    }
    let data: Option<String> = db
        .query_row(
            "SELECT data FROM legacy_records WHERE kind='undo_edits' AND identity=?",
            [json!([l, n]).to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let Some(data) = data else { return Ok(false) };
    let saved: Value = serde_json::from_str(&data)?;
    clear(db, l, n)?;
    for (table, columns) in TABLES {
        let fields = columns.split(',').count();
        let extract = (0..fields)
            .map(|i| format!("json_extract(value,'$[{i}]')"))
            .collect::<Vec<_>>()
            .join(",");
        let values = &saved[*table];
        let count=db.execute(&format!("INSERT INTO {table}(league,name,{columns}) SELECT ?1,?2,{extract} FROM json_each(?3) WHERE json_array_length(value)={fields}"),params![l,n,values.to_string()])?;
        ensure!(
            values.as_array().is_some_and(|v| v.len() == count),
            "Incomplete legacy Undo"
        );
    }
    validate_receipts(db)?;
    let s = snapshots::require(db, l, n)?;
    s.current_xml()?;
    Ok(true)
}
