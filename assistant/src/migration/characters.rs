use super::{Report, label, record, scrub, source::digest_id, source_label, stamp, string, touch};
use crate::{
    build::{self, Layout},
    item::{self, Item},
    profiles::{self, Settings},
    snapshots::{self, Body, Origin},
    storage, trade,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn compact(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(compact).collect::<Vec<_>>().join(",")),
        Value::Object(o) => {
            let mut keys = o.keys().collect::<Vec<_>>();
            keys.sort();
            format!(
                "{{{}}}",
                keys.into_iter()
                    .map(|k| format!("{}:{}", trade::legacy_json(&json!(k)), compact(&o[k])))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        _ => trade::legacy_json(v),
    }
}
pub(super) fn revision(state: &Value) -> Result<String> {
    let mut data = state.clone();
    let map = data
        .as_object_mut()
        .context("Expected a legacy character record")?;
    map.remove("auto_build");
    map.remove("auto_level");
    if let Some(export) = map.get_mut("export_sync").and_then(Value::as_object_mut) {
        export.remove("follow");
    }
    Ok(item::hash(&compact(&data)))
}
fn strip_credentials(root: &mut xmltree::Element) {
    root.attributes
        .retain(|key, v| !super::restricted(key) && !super::protected_string(v));
    root.children.retain(|node| match node {
        xmltree::XMLNode::Element(e) => {
            !super::restricted(&e.name) && !e.name.eq_ignore_ascii_case("Accounts")
        }
        xmltree::XMLNode::Text(s) | xmltree::XMLNode::CData(s) => !super::protected_string(s),
        _ => false,
    });
    for e in root
        .children
        .iter_mut()
        .filter_map(xmltree::XMLNode::as_mut_element)
    {
        strip_credentials(e)
    }
}
fn body(state: &Value) -> Result<Body> {
    if state["origin"] == "manual" && state["xml"].is_null() {
        return profiles::manual_body(state);
    }
    let mut root = build::parse(string(state, "xml")?)?;
    strip_credentials(&mut root);
    if let Some(id) = state["set_id"].as_str() {
        let items = root.get_mut_child("Items").context("Missing equipment")?;
        build::set(items, "activeItemSet", id);
    }
    let xml = build::encode(&root)?;
    let layout = Layout::from_xml(&xml)?;
    for (slot, gear) in state["imported"]
        .as_object()
        .context("Missing imported gear")?
    {
        if let Some(raw) = gear["raw"].as_str() {
            ensure!(
                layout
                    .slot(slot)
                    .is_some_and(|s| item::fingerprint(s) == item::fingerprint(raw)),
                "Legacy equipment and XML disagree"
            );
        }
    }
    Ok(Body{origin:Origin::Legacy,link:None,digest:item::hash(&xml),xml,totals:None,
        warnings:vec!["Legacy copy. Account and file links are disconnected. Recalculate before relying on totals.".into()]})
}
fn saved_at(state: &Value) -> Result<i64> {
    stamp(if state["imported_at"].is_null() {
        &state["updated"]
    } else {
        &state["imported_at"]
    })
}
pub(super) fn reports(
    tx: &Connection,
    state: &Value,
    body: &Body,
    l: &str,
    n: &str,
    at: i64,
) -> Result<()> {
    let layout = Layout::from_xml(&body.xml)?;
    let manual = state["pasted"].as_object().context("Missing pasted gear")?;
    let reports = state["reported_slots"].as_object();
    let slots = manual
        .keys()
        .chain(reports.into_iter().flat_map(|m| m.keys()))
        .collect::<BTreeSet<_>>();
    for slot in slots {
        label(slot)?;
        let report = &state["reported_slots"][slot];
        let local = manual.get(slot).unwrap_or(&state["gear"][slot]);
        let raw = if local.is_null() {
            None
        } else {
            Some(string(local, "raw")?)
        };
        if let Some(v) = raw {
            Item::parse(v)?;
        }
        let conflict = state["conflicts"].get(slot).is_some();
        let confirmed = report["confirmed_at"]
            .as_str()
            .map(storage::parse_time)
            .transpose()?;
        let source = source_label(report["source"].as_str().unwrap_or("manual"));
        let reported = report["reported_at"]
            .as_str()
            .map(storage::parse_time)
            .transpose()?
            .unwrap_or(at);
        let receipt = report["purchase_id"].as_i64();
        // Confirmations preserve a conflict through the native reconciliation rule.
        let prior = if conflict { None } else { layout.slot(slot) };
        let confirmed = if conflict && layout.slot(slot).is_none() {
            confirmed.or(Some(reported))
        } else {
            confirmed
        };
        tx.execute(
            "INSERT INTO manual_items VALUES(?,?,?,?,?,?,?,?,?,?)",
            params![
                l,
                n,
                layout.item_set,
                slot,
                raw,
                prior,
                reported,
                source,
                receipt,
                confirmed
            ],
        )?;
    }
    let level = &state["manual_level"];
    // Earlier versions stored corrections only in build.level. Preserve the
    // original XML for later reconciliation and materialize an overlay.
    let mut reported_level = level["level"].as_i64();
    if level.is_null() && state["xml"].is_string() && !state["build"]["level"].is_null() {
        let v = super::number(&state["build"]["level"])?;
        ensure!(
            v.fract() == 0. && (1.0..=100.0).contains(&v),
            "Invalid reported level"
        );
        if v != f64::from(layout.level) {
            reported_level = Some(v as i64);
        }
    }
    if let Some(v) = reported_level {
        let reported = level["reported_at"]
            .as_str()
            .or_else(|| state["updated"].as_str())
            .map(storage::parse_time)
            .transpose()?
            .unwrap_or(at);
        let confirmed = level["confirmed_at"]
            .as_str()
            .map(storage::parse_time)
            .transpose()?;
        tx.execute(
            "INSERT INTO level_reports VALUES(?,?,?,?,?,?)",
            params![
                l,
                n,
                v,
                reported,
                confirmed,
                !state["level_conflict"].is_null()
            ],
        )?;
    }
    if let Some(versions) = state["socket_versions"].as_object() {
        for (prior, current) in versions {
            let now = current.as_str().context("Invalid socket version")?;
            ensure!(
                digest_id(prior) && digest_id(now) && prior != now,
                "Invalid socket version"
            );
            tx.execute(
                "INSERT INTO socket_versions VALUES(?,?,?,?,?)",
                params![l, n, prior, now, at],
            )?;
        }
    }
    if let Some(map) = state["passive_map"].as_object() {
        let mut names = BTreeMap::new();
        for (id, name) in map {
            if let Some(name) = name.as_str() {
                names.insert(id.parse::<u32>()?, label(name)?);
            }
        }
        storage::save(
            tx,
            &format!("passive-names/{}", item::hash(&body.digest)),
            &names,
        )?;
    }
    let profile: Settings =
        serde_json::from_value(state.get("profile").cloned().unwrap_or(json!({})))?;
    profile.validate()?;
    let mut notes = json!({"notes":state["notes"],"skills":state["skills"],"build":state["build"],"observed_at":state["imported_at"],"passive_names":state["passive_names"]});
    if body.origin == Origin::Manual {
        for (slot, item) in state["imported"]
            .as_object()
            .context("Missing manual slot notes")?
        {
            notes["items"][slot] = item["name"].clone()
        }
    }
    scrub(&mut notes);
    tx.execute(
        "INSERT INTO profiles VALUES(?,?,?,?)",
        params![l, n, serde_json::to_string(&profile)?, notes.to_string()],
    )?;
    let saved = snapshots::require(tx, l, n)?;
    let current = Layout::from_xml(&saved.current_xml()?)?;
    if let Some(gear) = state["gear"].as_object() {
        for (slot, entry) in gear {
            if entry["partial"] == true {
                continue;
            }
            let expected = entry["raw"].as_str().map(item::fingerprint);
            ensure!(
                current.slot(slot).map(|t| item::fingerprint(t)) == expected,
                "Active equipment changed during conversion"
            );
        }
    }
    if let Some(value) = state["build"].get("level") {
        ensure!(
            super::number(value)? == current.level as f64,
            "Reported level changed during conversion"
        )
    }
    Ok(())
}
pub(super) fn convert(db: &Connection, tx: &Connection, report: &mut Report) -> Result<()> {
    let mut statement =
        db.prepare("SELECT name,league,state FROM characters ORDER BY league,name")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (n, l) = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
        snapshots::check_key(&l, &n)?;
        let state: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        ensure!(
            string(&state, "name")?.eq_ignore_ascii_case(&n)
                && string(&state, "league")?.eq_ignore_ascii_case(&l),
            "Character identity mismatch"
        );
        let body = body(&state)?;
        let saved = saved_at(&state)?;
        let updated = state["updated"]
            .as_str()
            .map(storage::parse_time)
            .transpose()?
            .unwrap_or(saved);
        touch(tx, &l, updated)?;
        tx.execute(
            "INSERT INTO builds(league,name,revision,synced,body) VALUES(?,?,1,?,?)",
            params![l, n, saved, serde_json::to_string(&body)?],
        )?;
        reports(tx, &state, &body, &l, &n, updated)?;
        record(
            tx,
            "character",
            &json!([l, n]),
            json!({"origin":state["origin"],"updated":state["updated"],"synced":state["imported_at"],
            "set_id":state["set_id"],"manual_level":state["manual_level"],"reported_slots":state["reported_slots"],
            "conflicts":state["conflicts"],"duplicate_slots":state["duplicate_slots"]}),
        )?;
    }
    if report.contains("build_restore") {
        let mut q=db.prepare("SELECT b.name,b.league,b.previous,b.applied,c.state FROM build_restore b LEFT JOIN characters c USING(name,league)")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let (n, l) = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
            let previous: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
            let active: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
            ensure!(
                previous["name"] == n && previous["league"] == l,
                "Undo belongs to a different character"
            );
            let prior = body(&previous)?;
            let stamp = saved_at(&previous)?;
            let valid = revision(&active)? == row.get::<_, String>(3)?;
            record(
                tx,
                "undo",
                &json!([l, n]),
                json!({"valid":valid,"previous":prior,"synced":stamp}),
            )?;
            if valid {
                super::undo::rehearse(tx, &l, &n, &prior, &previous, stamp)?;
                ensure!(
                    tx.execute(
                        "UPDATE builds SET undo=?,undo_at=? WHERE league=? AND name=?",
                        params![serde_json::to_string(&prior)?, stamp, l, n]
                    )? == 1,
                    "Missing Undo owner"
                );
                report.count("active_undo");
            } else {
                report.warn("A prior build no longer matched its applied revision. Preserved as history with Undo disabled.")
            }
        }
    }
    let mut q =
        db.prepare("SELECT seq,name,league,stamp,event,changes,gear FROM history ORDER BY seq")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let (n, l, t, event) = (
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        );
        let mut changes: Value = serde_json::from_str(&r.get::<_, String>(5)?)?;
        scrub(&mut changes);
        tx.execute(
            "INSERT INTO journal VALUES(?,?,?,?,?,?)",
            params![
                id,
                l,
                n,
                storage::parse_time(&t)?,
                label(&event)?,
                changes.to_string()
            ],
        )?;
        let gear: Value = serde_json::from_str(&r.get::<_, String>(6)?)?;
        record(
            tx,
            "gear_history",
            &json!(id),
            json!({"observed":t,"gear":gear}),
        )?;
    }
    if report.contains("character_pages") {
        let mut q = db.prepare("SELECT name,league,url FROM character_pages")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let (n, l, url) = (
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            );
            snapshots::check_key(&l, &n)?;
            if let Ok(url) = snapshots::bookmark::validate(&l, &n, &url)
                && snapshots::get(tx, &l, &n)?.is_some()
            {
                snapshots::bookmark::set(tx, &l, &n, Some(&url))?;
                report.count("bookmarks")
            } else {
                report.warn("Invalid legacy page bookmarks were excluded.")
            }
        }
    }
    Ok(())
}
