//! Build preview, optimistic commit and one-step undo. The network and calculator
//! never run with a SQLite transaction open.
mod verify;
use crate::{
    account::{Account, Character, Member},
    build::{self, Layout},
    engine::{Stats, worker::Worker},
    item::hash,
    storage,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Origin {
    Official,
    Local,
    Synthetic,
    Legacy,
}
impl Origin {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Official => "GGG snapshot",
            Self::Local => "Local build",
            Self::Synthetic => "Synthetic fixture",
            Self::Legacy => "Legacy copy",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Body {
    pub origin: Origin,
    pub link: Option<Member>,
    pub digest: String,
    pub xml: String,
    pub totals: Option<Stats>,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub league: String,
    pub name: String,
    pub revision: i64,
    pub synced: i64,
    pub body: Body,
    pub undo: bool,
    pub manual: build::Changes,
    pub conflicts: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub league: String,
    pub name: String,
    pub revision: i64,
    pub synced: i64,
    pub origin: Origin,
    pub level: u32,
    pub class: String,
    pub skill: String,
    pub main_group: Option<usize>,
    pub skills: Vec<build::Skill>,
    pub weapon_set: u32,
    pub linked: bool,
    pub undo: bool,
    pub warnings: Vec<String>,
    pub conflicts: Vec<String>,
}
impl Snapshot {
    pub fn summary(&self) -> Result<Summary> {
        let layout = Layout::from_xml(&self.body.xml)?;
        Ok(Summary {
            league: self.league.clone(),
            name: self.name.clone(),
            revision: self.revision,
            synced: self.synced,
            origin: self.body.origin.clone(),
            class: if layout.ascendancy != "None" {
                layout.ascendancy.clone()
            } else {
                layout.class.clone()
            },
            level: layout.level,
            skill: layout
                .main_skill()
                .map(|s| s.name.clone())
                .unwrap_or_default(),
            main_group: layout.main_skill().map(|s| s.group),
            skills: layout.skills,
            weapon_set: layout.weapon_set,
            linked: self.body.origin == Origin::Official && self.body.link.is_some(),
            undo: self.undo,
            warnings: self.body.warnings.clone(),
            conflicts: self.conflicts.clone(),
        })
    }
    pub fn current_xml(&self) -> Result<String> {
        build::variant(&self.body.xml, &self.manual, None, None)
    }
}
pub fn check_key(league: &str, name: &str) -> Result<()> {
    crate::trade::league(league)?;
    ensure!(
        !name.is_empty()
            && name.trim() == name
            && name.len() <= 256
            && !name.chars().any(char::is_control)
            && !name.contains(['\\', '/']),
        "Select a character"
    );
    Ok(())
}
pub fn get(db: &Connection, league: &str, name: &str) -> Result<Option<Snapshot>> {
    check_key(league, name)?;
    let Some((name,revision,synced,body,undo))=db.query_row("SELECT name,revision,synced,body,undo IS NOT NULL FROM builds WHERE league=? AND name=?",params![league,name],|r|Ok((r.get::<_,String>(0)?,r.get(1)?,r.get(2)?,r.get::<_,String>(3)?,r.get(4)?))).optional()?else{return Ok(None)};
    let body: Body = serde_json::from_str(&body)?;
    if let Some(link) = &body.link {
        link.validate()?;
        ensure!(
            link.league == league && link.name == name,
            "Saved character identity mismatch"
        );
    }
    let mut statement = db.prepare(
        "SELECT slot,raw,conflict FROM manual_items WHERE league=? AND name=? ORDER BY slot",
    )?;
    let mut rows = statement.query(params![league, name])?;
    let mut manual = BTreeMap::new();
    let mut conflicts = vec![];
    while let Some(row) = rows.next()? {
        let slot: String = row.get(0)?;
        if row.get(2)? {
            conflicts.push(slot.clone())
        }
        manual.insert(slot, row.get(1)?);
    }
    Ok(Some(Snapshot {
        league: league.to_owned(),
        name,
        revision,
        synced,
        body,
        undo,
        manual,
        conflicts,
    }))
}
pub fn require(db: &Connection, league: &str, name: &str) -> Result<Snapshot> {
    get(db, league, name)?.context("No saved character with this name in the selected league")
}
pub fn list(db: &Connection, league: &str) -> Result<Vec<Summary>> {
    crate::trade::league(league)?;
    let mut stmt =
        db.prepare("SELECT name FROM builds WHERE league=? ORDER BY synced DESC,name")?;
    stmt.query_map([league], |r| r.get::<_, String>(0))?
        .map(|name| require(db, league, &name?)?.summary())
        .collect()
}
#[derive(Clone, Debug)]
pub struct Preview {
    pub league: String,
    pub name: String,
    pub previous: i64,
    pub body: Body,
    pub(crate) passive_labels: Option<BTreeMap<u32, String>>,
    prior_link: Option<Member>,
    epoch: Option<u64>,
}
impl Preview {
    pub fn summary(&self) -> Result<Summary> {
        Snapshot {
            league: self.league.clone(),
            name: self.name.clone(),
            revision: self.previous + 1,
            synced: 0,
            body: self.body.clone(),
            undo: self.previous > 0,
            manual: BTreeMap::new(),
            conflicts: vec![],
        }
        .summary()
    }
    pub fn reused(&self, old: &Snapshot) -> bool {
        old.body.digest == self.body.digest
            && old.body.origin == self.body.origin
            && old.body.link == self.body.link
            && old
                .body
                .totals
                .as_ref()
                .and_then(|s| s.provenance.as_ref())
                .map(|p| &p.engine_hash)
                == self
                    .body
                    .totals
                    .as_ref()
                    .and_then(|s| s.provenance.as_ref())
                    .map(|p| &p.engine_hash)
    }
}
fn preview(
    league: &str,
    name: &str,
    old: Option<&Snapshot>,
    body: Body,
    epoch: Option<u64>,
) -> Result<Preview> {
    check_key(league, name)?;
    if let Some(old) = old {
        ensure!(
            old.name == name && old.league == league,
            "The selection changed"
        );
        ensure!(
            old.body.origin != Origin::Synthetic || body.origin == Origin::Synthetic,
            "Synthetic and real characters must be separate"
        );
        if let Some(link) = &old.body.link {
            ensure!(
                body.link.as_ref().is_some_and(|m| m.same(link)),
                "This name is already linked to a different character"
            );
        }
    }
    Ok(Preview {
        league: league.to_owned(),
        name: name.to_owned(),
        previous: old.map_or(0, |s| s.revision),
        passive_labels: None,
        prior_link: old.and_then(|s| s.body.link.clone()),
        body,
        epoch,
    })
}
/// Local files are one-time reads. Never open a file from a path embedded in XML.
pub fn local(
    league: &str,
    name: &str,
    old: Option<&Snapshot>,
    xml: &str,
    worker: Option<&mut Worker>,
) -> Result<Preview> {
    let doc = build::parse(xml)?;
    let layout = Layout::read(&doc)?;
    ensure!(
        doc.get_child("Build")
            .and_then(|b| build::attr(b, "targetVersion"))
            == Some("0_1"),
        "Use PoB2 XML"
    );
    let mut warnings = vec![];
    let (xml, totals) = if let Some(engine) = worker {
        let pinned = build::variant(xml, &build::Changes::new(), None, None)?;
        let saved = engine.round_trip(&pinned)?;
        let pair = engine.calculate(vec![pinned, saved.clone()])?;
        ensure!(
            pair[0].equivalent(&pair[1]) && layout.level == pair[1].level,
            "The local build did not survive a save and reload"
        );
        verify::preserved(xml, &saved)?;
        if let Some(warning) = &pair[1].mechanic_warning {
            warnings.push(warning.clone())
        }
        (saved, Some(pair[1].clone()))
    } else {
        warnings.push("Stats only. The local XML has not been simulated.".into());
        (xml.into(), None)
    };
    let digest = hash(&xml);
    preview(
        league,
        name,
        old,
        Body {
            origin: Origin::Local,
            link: None,
            digest,
            xml,
            totals,
            warnings,
        },
        None,
    )
}
pub fn synthetic(
    member: &Member,
    envelope: serde_json::Value,
    old: Option<&Snapshot>,
    worker: &mut Worker,
) -> Result<Preview> {
    ensure!(
        old.is_none_or(|s| s.body.origin == Origin::Synthetic),
        "A fixture cannot replace a live or local build"
    );
    let character = Character::parse(&member.account, member, envelope)?;
    stage(old, &character, worker, None)
}
pub fn download(
    account: &Account,
    selected: &Member,
    old: Option<&Snapshot>,
    worker: &mut Worker,
) -> Result<Preview> {
    let epoch = account.generation();
    if let Some(s) = old {
        ensure!(
            s.body.origin != Origin::Synthetic,
            "Choose a different name for the fixture"
        );
        if let Some(link) = &s.body.link {
            ensure!(selected.same(link), "The saved link changed")
        }
    }
    let character = account.download(selected)?;
    ensure!(
        account.generation() == epoch,
        "Account changed during download"
    );
    stage(old, &character, worker, Some(epoch))
}
fn stage(
    old: Option<&Snapshot>,
    character: &Character,
    worker: &mut Worker,
    epoch: Option<u64>,
) -> Result<Preview> {
    let member = &character.member;
    let previous = old.map_or("", |s| s.body.xml.as_str());
    if let Some(s) = old {
        let layout = Layout::from_xml(previous)?;
        ensure!(
            s.league == member.league && s.name == member.name && member.level >= layout.level,
            "Identity mismatch or level regression"
        );
        if let Some(link) = &s.body.link {
            ensure!(link.same(member), "Account or character changed")
        }
    }
    let xml = worker.import(previous, character.inner.clone())?;
    let mut warnings = vec![];
    let xml = verify::restore(previous, &xml, &mut warnings)?;
    let saved = worker.round_trip(&xml)?;
    let pair = worker.calculate(vec![xml.clone(), saved.clone()])?;
    ensure!(
        pair[0].equivalent(&pair[1]),
        "The imported calculation changed on reload"
    );
    for (doc, stats) in [(&xml, &pair[0]), (&saved, &pair[1])] {
        verify::imported(character, doc, stats, &mut warnings)?;
        if !previous.is_empty() {
            verify::preserved(previous, doc)?
        }
    }
    warnings.sort();
    warnings.dedup();
    let body = Body {
        origin: if epoch.is_some() {
            Origin::Official
        } else {
            Origin::Synthetic
        },
        link: Some(member.clone()),
        digest: character.digest(),
        xml: saved,
        totals: Some(pair[1].clone()),
        warnings,
    };
    preview(&member.league, &member.name, old, body, epoch)
}

/// A result for an old UI selection must never commit to the new selection.
/// The lock spans only the final SQLite commit, never network or calculation.
#[derive(Clone, Default)]
pub struct Selection(std::sync::Arc<std::sync::Mutex<u64>>);
impl Selection {
    pub fn change(&self) {
        let mut v = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *v = v.wrapping_add(1)
    }
    pub fn ticket(&self) -> Ticket {
        Ticket(
            self.clone(),
            *self.0.lock().unwrap_or_else(|e| e.into_inner()),
        )
    }
}
pub struct Ticket(Selection, u64);
impl Ticket {
    fn with_current<T>(&self, save: impl FnOnce() -> Result<T>) -> Result<T> {
        let selected = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(
            *selected == self.1,
            "Selection changed. Discarded the late reply."
        );
        save()
    }
}
#[derive(Debug, Serialize)]
pub struct Saved {
    pub snapshot: Snapshot,
    pub duplicate: bool,
}
fn reconcile(db: &Connection, league: &str, name: &str, xml: &str) -> Result<()> {
    let gear = Layout::from_xml(xml)?;
    let mut statement =
        db.prepare("SELECT slot,raw,previous FROM manual_items WHERE league=? AND name=?")?;
    let mut rows = statement.query(params![league, name])?;
    while let Some(row) = rows.next()? {
        let slot: String = row.get(0)?;
        let manual: Option<String> = row.get(1)?;
        let before: Option<String> = row.get(2)?;
        let current = gear.slot(&slot);
        let conflict = manual.as_ref() != current && before.as_ref() != current;
        db.execute(
            "UPDATE manual_items SET conflict=? WHERE league=? AND name=? AND slot=?",
            params![conflict, league, name, slot],
        )?;
    }
    Ok(())
}
pub fn commit(
    db: &mut Connection,
    preview: &Preview,
    account: Option<&Account>,
    ticket: &Ticket,
    at: i64,
) -> Result<Saved> {
    let (league, name) = (&preview.league, &preview.name);
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let old = get(&tx, league, name)?;
    ensure!(
        old.as_ref().map_or(0, |s| s.revision) == preview.previous
            && old.as_ref().and_then(|s| s.body.link.as_ref()) == preview.prior_link.as_ref(),
        "The saved character changed. Refresh the preview to include those edits."
    );
    if let Some(labels) = &preview.passive_labels {
        storage::save(
            &tx,
            &format!("passive-names/{}", hash(&preview.body.digest)),
            labels,
        )?;
    }
    let duplicate = old.as_ref().is_some_and(|s| preview.reused(s));
    if duplicate {
        tx.execute(
            "UPDATE builds SET synced=? WHERE league=? AND name=?",
            params![at, league, name],
        )?;
    } else {
        let body = serde_json::to_string(&preview.body)?;
        tx.execute("INSERT INTO builds(league,name,revision,synced,body) VALUES(?1,?2,1,?3,?4)
            ON CONFLICT(league,name) DO UPDATE SET revision=builds.revision+1,undo=builds.body,undo_at=builds.synced,synced=excluded.synced,body=excluded.body",params![league,name,at,body])?;
        reconcile(&tx, league, name, &preview.body.xml)?;
    }
    storage::touch(&tx, league, at)?;
    let snapshot = require(&tx, league, name)?;
    ticket.with_current(|| {
        if preview.body.origin == Origin::Official {
            let link = preview.body.link.as_ref().context("Missing account link")?;
            account.context("Sign in again before saving")?.for_current(
                preview.epoch.context("Missing account generation")?,
                &link.account,
                || Ok(tx.commit()?),
            )
        } else {
            Ok(tx.commit()?)
        }
    })?;
    Ok(Saved {
        snapshot,
        duplicate,
    })
}
pub fn undo(
    db: &mut Connection,
    league: &str,
    name: &str,
    revision: i64,
    ticket: &Ticket,
) -> Result<Snapshot> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure!(tx.execute("UPDATE builds SET body=undo,synced=undo_at,revision=revision+1,undo=NULL,undo_at=NULL WHERE league=? AND name=? AND revision=? AND undo IS NOT NULL",params![league,name,revision])?==1,"No matching undo point. Refresh this character first.");
    let before = require(&tx, league, name)?;
    reconcile(&tx, league, name, &before.body.xml)?;
    let out = require(&tx, league, name)?;
    ticket.with_current(|| Ok(tx.commit()?))?;
    Ok(out)
}
pub fn report(
    db: &mut Connection,
    s: &Snapshot,
    slot: &str,
    replacement: Option<Option<&str>>,
    at: i64,
) -> Result<Snapshot> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let gear = Layout::from_xml(&s.body.xml)?;
    ensure!(
        tx.execute(
            "UPDATE builds SET revision=revision+1 WHERE league=? AND name=? AND revision=?",
            params![s.league, s.name, s.revision]
        )? == 1,
        "The saved character changed during this edit"
    );
    if let Some(raw) = replacement {
        ensure!(
            slot.len() <= 100 && !slot.trim().is_empty() && !slot.chars().any(char::is_control),
            "Invalid slot"
        );
        if let Some(text) = raw {
            crate::item::Item::parse(text)?;
        }
        tx.execute("INSERT INTO manual_items(league,name,slot,raw,previous,reported,conflict) VALUES(?,?,?,?,?,?,0) ON CONFLICT(league,name,slot) DO UPDATE SET raw=excluded.raw,previous=excluded.previous,reported=excluded.reported,conflict=0",params![s.league,s.name,slot,raw,gear.slot(slot),at])?;
    } else {
        tx.execute(
            "DELETE FROM manual_items WHERE league=? AND name=? AND slot=?",
            params![s.league, s.name, slot],
        )?;
    }
    let out = require(&tx, &s.league, &s.name)?;
    tx.commit()?;
    Ok(out)
}
