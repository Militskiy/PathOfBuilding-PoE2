use super::*;
use crate::{
    build::Layout,
    engine::DEMO,
    item::{self, Item},
    loot::history,
    plans, price, profiles, purchases,
    snapshots::{self, Selection},
    stash,
};
use rusqlite::Connection;
use tempfile::TempDir;

const L: &str = "Practice";
const N: &str = "Sample";
const TIME: &str = "2026-02-14T16:30:51+00:00";
const RING: &str = include_str!("../../fixtures/ring.txt");
const GLOVE: &str = include_str!("../../fixtures/progression-gloves.txt");
const BOOT: &str = include_str!("../../fixtures/progression-boots.txt");
const SECRET: &str = "EXCLUDED_SENTINEL_X";
struct Fixture {
    live: Connection,
    root: TempDir,
    home: PathBuf,
}
fn save(root: &Path, path: &str, data: Value) -> Result<()> {
    let f = root.join(path);
    fs::create_dir_all(f.parent().unwrap())?;
    fs::write(f, data.to_string())?;
    Ok(())
}
fn fixture() -> Result<Fixture> {
    let root = tempfile::tempdir()?;
    let old = root.path().join("old");
    fs::create_dir(&old)?;
    let db = Connection::open(old.join("assistant.sqlite3"))?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")?;
    db.execute_batch(include_str!("../../tests/common/legacy.sql"))?;
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let prior = json!({"name":N,"league":L,"origin":"PoB2","xml":DEMO,"set_id":"1","build":{"level":"1"},
        "imported":{},"pasted":{},"reported_slots":{},"conflicts":{},"gear":{},"imported_at":TIME,"updated":TIME});
    let mut current = prior.clone();
    current["xml"] = json!(DEMO.replace("+14 to maximum Life", "+24 to maximum Life"));
    current["build"]["level"] = json!("65");
    current["manual_level"] = json!({"level":65,"reported_at":TIME});
    current["pasted"]["Gloves"] = json!({"raw":GLOVE});
    current["gear"]["Gloves"] = json!({"raw":GLOVE});
    current["reported_slots"]["Gloves"] =
        json!({"source":"purchase","reported_at":TIME,"purchase_id":19});
    current["profile"] = json!({"weights":{"evasion":0.1}});
    current["access_token"] = json!(SECRET);
    current["xml"]=json!(current["xml"].as_str().unwrap().replace("</PathOfBuilding2>",&format!("<Notes>account?refreshToken={SECRET}</Notes><Accounts><OAuth>{SECRET}</OAuth></Accounts></PathOfBuilding2>")));
    current["notes"] =
        json!([format!("header Authorization: Bearer {SECRET}"),{"session_id":SECRET}]);
    current["export_sync"] = json!({"follow":true,"refresh_token":SECRET});
    current["source"] = json!("not imported");
    let mut other = prior.clone();
    other["league"] = json!("Second");
    for state in [&current, &other] {
        db.execute(
            "INSERT INTO characters VALUES(?,?,?)",
            params![N, state["league"].as_str(), state.to_string()],
        )?;
    }
    db.execute(
        "INSERT INTO build_restore VALUES(?,?,?,?)",
        params![N, L, prior.to_string(), characters::revision(&current)?],
    )?;
    db.execute(
        "INSERT INTO history VALUES(7,?,?,?,'slot update','{}',?)",
        params![N, L, TIME, current["gear"].to_string()],
    )?;
    let search = json!({"league":L,"slots":["Boots","Gloves"],"budget":{"balances":{"ex":8},"reserve":{"ex":3},"cap":5,"convert":false},
        "assisted":{"level":65,"future_level":80,"edits":{"Boots":{"minimums":{"life":50.}}}},
        "listings":[{"id":"glove","slots":["Gloves"],"price":{"ex":2},"observed_at":TIME,"item":GLOVE},
                    {"id":"step","slots":["Boots"],"price":{"ex":3},"observed_at":TIME,"item":BOOT}]});
    db.execute(
        "INSERT INTO searches VALUES(?,?,'maps',?)",
        params![N, L, search.to_string()],
    )?;
    db.execute(
        "INSERT INTO purchases VALUES(19,?,?,'maps','glove',?,?,?, ?,?,?,1,NULL)",
        params![
            N,
            L,
            item::fingerprint(GLOVE),
            GLOVE,
            r#"{"ex":"2"}"#,
            r#"{"ex":"1"}"#,
            TIME,
            TIME
        ],
    )?;
    let entries =
        json!([{"kind":"item","raw":RING},{"kind":"currency","code":"div","quantity":null}]);
    db.execute(
        "INSERT INTO stash_batches VALUES(33,?,'Check','file',?,?)",
        params![L, TIME, entries.to_string()],
    )?;
    db.execute(
        "UPDATE sqlite_sequence SET seq=42 WHERE name='stash_batches'",
        [],
    )?;
    db.execute(
        "INSERT INTO stash_items VALUES(4,?,'Gear','file',?,?,?,?)",
        params![
            L,
            TIME,
            item::fingerprint(RING),
            RING,
            r#"["Ring 1","Ring 2"]"#
        ],
    )?;
    for (i, l, n) in [(7, L, 8), (9, "Second", 4), (10, L, 12)] {
        db.execute(
            "INSERT INTO currency_log VALUES(?,?,'Currency','ex',?,?,'manual')",
            params![i, l, n, TIME],
        )?;
    }
    let rules = crate::score::apply(&Default::default())?;
    for (id, owner, raw) in [
        (12, "", RING.to_owned()),
        (16, "", RING.replace("+19", "+21")),
        (20, N, RING.to_owned()),
    ] {
        let item = Item::parse(&raw)?;
        let grade = crate::score::grade(&item, &rules);
        let details = json!({"observed":TIME,"source":"file","preference":"balanced","action":"review","rule_id":"original","reason":"Original assessment","substats":grade});
        db.execute(
            "INSERT INTO loot_versions VALUES(?,?,?,?,?,?)",
            params![id, owner, L, item.id(), raw, details.to_string()],
        )?;
    }
    db.execute("INSERT INTO loot_spend VALUES(12,16,4,?)", [TIME])?;
    market_tables(&db)?;
    let key = item::hash(L);
    let search = trade::filters::loot(L, &Item::parse(RING)?, true)?.unwrap();
    save(
        &old,
        &format!("loot-prices/{key}/{}.json", search.key),
        json!({"league":L,"key":search.key,"url":search.url,"observed_at":TIME,"broader":false,"matches":3,"asks":["ex=6","ex=7","ex=8"]}),
    )?;
    save(
        &old,
        &format!("loot-prices/{key}/exchange.json"),
        json!({"league":L,"prices":{"aug":{"unit":"ex","each":"0.5","observed_at":TIME}}}),
    )?;
    save(
        &old,
        &format!("rates/{key}.json"),
        json!({"league":L,"reference":{"ex":"1","div":"300","chaos":"10"},"rates_at":TIME}),
    )?;
    save(
        &old,
        "character-list.json",
        json!({"stamp":123456789,"members":[{"name":N,"league":L,"level":65,"class_name":"Ranger","pin":SECRET}]}),
    )?;
    save(
        &old,
        "desktop-skills.json",
        json!({"Practice":{"Sample":{"Blade of Night":"Blade of Night","note":format!("Authorization: Bearer {SECRET}")}}}),
    )?;
    save(&old, "loot-rules.json", json!({"ring":{"keep":65}}))?;
    save(&old, "registration.json", json!({"token":SECRET}))?;
    save(
        &old,
        "PoB2Desktop/settings.json",
        json!({"client_secret":SECRET}),
    )?;
    db.execute_batch("BEGIN IMMEDIATE; INSERT INTO currency_log VALUES(11,'Practice','Currency','ex',999,'2026-02-14T16:30:51+00:00','manual');")?;
    let home = root.path().join("native");
    Ok(Fixture {
        live: db,
        root,
        home,
    })
}
fn market_tables(db: &Connection) -> Result<()> {
    db.execute_batch(r#"
    CREATE TABLE character_pages(name,league,url);
    INSERT INTO character_pages VALUES('Sample','Practice','https://poe.ninja/poe2/profile/example/Practice/character/Sample');
    CREATE TABLE unique_prices(league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count);
    INSERT INTO unique_prices VALUES('Practice','HeadHunter','Heavy Belt','default',0,'estimate','fixture','2026-02-14T16:30:51+00:00','ex','200',9);
    CREATE TABLE economy_unique(league,name,base,variant,corrupted,kind,source,observed,unit,amount,listing_count,category);
    INSERT INTO economy_unique VALUES('Practice','HeadHunter','Heavy Belt','default',0,'estimate','fixture','2026-02-14T16:30:51+00:00','ex','250',8,'UniqueArmour');
    CREATE TABLE market_snapshots(league,refreshed,categories);
    INSERT INTO market_snapshots VALUES('Practice','2026-02-14T16:30:51+00:00','{"UniqueArmour":{"count":1,"unpriced":2}}');
    CREATE TABLE market_attempts(league,started,finished,error);
    INSERT INTO market_attempts VALUES('Practice','2026-02-15T16:30:51+00:00','2026-02-15T16:30:52+00:00','EXCLUDED_SENTINEL_X');
    CREATE TABLE exchange_cache(league,payload);
    INSERT INTO exchange_cache VALUES('Practice','{"feeds":{}}');
    CREATE TABLE exchange_prices(league,code,observed,details);
    INSERT INTO exchange_prices VALUES('Practice','div','2026-02-14T16:30:51+00:00','{"name":"Divine Orb","ex_value":"310","basis":"traded","volume":12}');
    CREATE TABLE exchange_quotes(league,code,buy,sell,observed);
    INSERT INTO exchange_quotes VALUES('Practice','div','330','320','2026-02-14T16:30:51+00:00');
    CREATE TABLE catalog(kind,key,name,data);
    INSERT INTO catalog VALUES('source','repoe','fixture','{"version":"fixture"}'),('base','ring','Iron Ring','{"item_class":"Rings"}'),('modifier','life','Life','{"groups":["Life"],"text":"+20 to maximum Life"}');
    CREATE TABLE base_pool(base,pool);
    INSERT INTO base_pool VALUES('ring',1);
    CREATE TABLE affixes(pool,kind,family,mod,level,tier,effect,groups_json);
    INSERT INTO affixes VALUES(1,'prefix','Life','life',1,1,'+20 to maximum Life','["Life"]');
    "#)?;
    Ok(())
}

impl Fixture {
    fn source(&self) -> PathBuf {
        self.root.path().join("old")
    }
    fn preview(&self) -> Command {
        Command {
            from: Some(self.source()),
            resume: None,
            status: false,
            apply: false,
            expected: None,
        }
    }
    fn apply(&self, id: &str) -> Command {
        Command {
            expected: Some(id.into()),
            apply: true,
            ..self.preview()
        }
    }
    fn resume(&self, id: &str) -> Command {
        Command {
            resume: Some(id.into()),
            from: None,
            apply: true,
            ..self.preview()
        }
    }
    fn status(&self) -> Result<Value> {
        Command {
            from: None,
            status: true,
            ..self.preview()
        }
        .run(&self.home)
    }
    fn backup(&self, id: &str) -> PathBuf {
        self.home.join("v1/migrations").join(id)
    }
    fn inspect(&self) -> Result<Vec<Vec<u8>>> {
        let mut data = vec![];
        for suffix in ["", "-wal", "-shm"] {
            let path = self.source().join(format!("assistant.sqlite3{suffix}"));
            let meta = path.metadata()?;
            data.push(format!("{:?}:{}", meta.modified()?, meta.len()).into_bytes());
            // SQLite holds byte-range locks on the live SHM index on Windows.
            if suffix != "-shm" {
                data.push(fs::read(path).with_context(|| format!("source {suffix}"))?);
            }
        }
        Ok(data)
    }
    fn id(&self) -> Result<String> {
        Ok(self.preview().run(&self.home)?["report"]["fingerprint"]
            .as_str()
            .unwrap()
            .into())
    }
}
fn interrupt(at: &str) -> impl Fn(&str) -> Result<()> + '_ {
    move |stage| {
        ensure!(stage != at, "simulated interruption");
        Ok(())
    }
}
fn scalar(db: &Connection, sql: &str) -> Result<i64> {
    Ok(db.query_row(sql, [], |r| r.get(0))?)
}
#[test]
fn preview_live_wal_resume_preserve_ids_and_undo() -> Result<()> {
    let f = fixture()?;
    let before = f.inspect()?;
    assert!(!before[3].is_empty());
    let p = f.preview().run(&f.home)?;
    assert_eq!(p["mode"], "preview");
    let report = &p["report"];
    assert_eq!(report["wal_bytes"], before[3].len());
    assert_eq!(report["companions"], 6);
    let id = report["fingerprint"].as_str().unwrap();
    for (name, n) in [
        ("builds", 2),
        ("level_reports", 1),
        ("manual_items", 1),
        ("active_undo", 1),
        ("searches", 1),
        ("observations", 1),
        ("batches", 1),
        ("purchases", 1),
        ("drops", 3),
        ("reported_costs", 1),
        ("currency_log", 3),
        ("owned", 1),
        ("catalog_records", 3),
    ] {
        assert_eq!(report["converted"][name], n, "converted {name}")
    }
    assert_eq!(report["leagues"].as_array().unwrap().len(), 2);
    assert!(!f.home.exists());
    assert_eq!(f.inspect()?, before);
    assert!(
        f.apply(id)
            .process(&f.home, interrupt("drops"))
            .unwrap_err()
            .to_string()
            .contains("interruption")
    );
    assert_eq!(
        scalar(
            &storage::open(&f.home, false)?,
            "SELECT count(*) FROM builds"
        )?,
        0
    );
    let status = f.status()?;
    assert_eq!(status["backups"][0]["verified"], true);
    assert!(status["backups"][0]["applied"].is_null());
    let a = f.resume(id).run(&f.home)?;
    assert_eq!(a["mode"], "applied");
    assert_eq!(a["catalog"], "restored");
    let again = f.apply(id).run(&f.home)?;
    assert_eq!(again["mode"], "already applied");
    assert_eq!(again["sha256"], a["sha256"]);
    assert_eq!(f.inspect()?, before);
    assert!(!f.live.is_autocommit());
    for path in [
        storage::database(&f.home),
        crate::catalog::path(&f.home),
        f.backup(id).join("optimizer.sqlite3"),
        f.backup(id).join("receipt.json"),
        f.backup(id).join("catalog.sqlite3"),
    ] {
        assert!(!String::from_utf8_lossy(&fs::read(path)?).contains(SECRET))
    }
    assert_eq!(
        scalar(
            &crate::catalog::require(&f.home)?,
            "SELECT count(*) FROM records"
        )?,
        3
    );
    let mut db = storage::open(&f.home, true)?;
    let s = snapshots::require(&db, L, N)?;
    assert!(s.undo);
    let list = snapshots::list(&db, L)?;
    assert_eq!(list[0].preferred_group, Some(1));
    assert!(snapshots::bookmark::get(&db, L, N)?.is_some());
    assert_eq!(snapshots::list(&db, "Second")?[0].preferred_group, None);
    assert_eq!(s.synced, storage::parse_time(TIME)?);
    let xml = s.current_xml()?;
    let layout = Layout::from_xml(&xml)?;
    assert_eq!(layout.level, 65);
    assert_eq!(layout.item_set, "1");
    assert!(xml.contains("Experiment"));
    assert!(layout.gear["Boots"].contains("+24 to maximum Life"));
    assert!(layout.gear["Gloves"].contains("Trial Guard"));
    assert_eq!(profiles::profile(&db, &s)?.weights["evasion"], 0.1);
    let second = snapshots::require(&db, "Second", N)?;
    assert_eq!(Layout::from_xml(&second.current_xml()?)?.level, 1);
    assert!(!second.undo);
    assert_eq!(plans::get(&db, &s, "maps")?.listings.len(), 2);
    let receipts = purchases::receipts(&db, &s, s.synced)?;
    assert_eq!(receipts[0].purchase_id, 19);
    assert_eq!(receipts[0].status, purchases::Status::Equipped);
    assert_eq!(receipts[0].paid["ex"].to_string(), "1");
    assert_eq!(stash::wallet(&db, L, None, true)?.balances["ex"], 12);
    assert_eq!(stash::wallet(&db, "Second", None, true)?.balances["ex"], 4);
    let pending = stash::review(&db, L, 33)?;
    assert_eq!(pending.entries.len(), 2);
    assert!(serde_json::to_value(&pending.entries)?[1]["quantity"].is_null());
    assert_eq!(
        scalar(&db, "SELECT seq FROM sqlite_sequence WHERE name='batches'")?,
        42
    );
    assert_eq!(scalar(&db, "SELECT id FROM owned")?, 4);
    assert_eq!(
        scalar(
            &db,
            "SELECT ex FROM reported_costs WHERE before_id=12 AND after_id=16"
        )?,
        4
    );
    assert_eq!(history::get(&db, L, N, 20, false)?.owner, N);
    assert_eq!(history::get(&db, L, N, 12, true)?.loot_id, Some(12));
    assert!(history::get(&db, L, "", 20, false).is_err());
    assert_eq!(price::rate(&db, L, "div", s.synced)?.unwrap().ex, 325.);
    let restored = snapshots::undo(&mut db, L, N, s.revision, &Selection::default().ticket())?;
    assert!(restored.body.xml.contains("+14 to maximum Life"));
    assert!(!restored.undo);
    assert_eq!(Layout::from_xml(&restored.current_xml()?)?.level, 1);
    assert!(restored.manual.is_empty());
    assert!(restored.reported.is_empty());
    assert!(restored.level_report.is_none());
    assert_eq!(purchases::receipts(&db, &restored, s.synced)?.len(), 1);
    assert_eq!(f.inspect()?, before);
    Ok(())
}

#[test]
fn catalog_restart_needs_only_backup_and_keeps_newer_index() -> Result<()> {
    let f = fixture()?;
    let id = f.id()?;
    assert!(
        f.apply(&id)
            .process(&f.home, interrupt("committed"))
            .is_err()
    );
    let cat = crate::catalog::path(&f.home);
    assert!(!cat.exists());
    assert_eq!(
        scalar(
            &storage::open(&f.home, false)?,
            "SELECT count(*) FROM builds"
        )?,
        2
    );
    f.live.execute_batch("ROLLBACK;PRAGMA user_version=9;")?;
    assert!(f.preview().run(&f.home).is_err());
    let resumed = f.resume(&id).run(&f.home)?;
    assert_eq!(resumed["mode"], "already applied");
    assert_eq!(resumed["catalog"], "restored");
    let new = Connection::open(&cat)?;
    new.execute("UPDATE records SET name='Newer' WHERE kind='base'", [])?;
    drop(new);
    let bytes = fs::read(&cat)?;
    assert_eq!(
        f.resume(&id).run(&f.home)?["catalog"],
        "preserved existing index"
    );
    assert_eq!(bytes, fs::read(cat)?);
    Ok(())
}
#[test]
fn unsupported_or_changed_source_never_writes() -> Result<()> {
    let f = fixture()?;
    let id = f.id()?;
    f.live.execute_batch("COMMIT;")?;
    assert!(
        f.apply(&id)
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
    assert!(f.preview().run(&f.source().join("native")).is_err());
    assert!(f.preview().run(f.root.path()).is_err());
    f.live
        .execute_batch("ALTER TABLE characters ADD token TEXT;")?;
    assert!(
        f.preview()
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("columns")
    );
    f.live
        .execute_batch("CREATE VIEW example AS SELECT * FROM characters;")?;
    assert!(
        f.preview()
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("objects")
    );
    assert!(!f.home.exists());
    Ok(())
}
#[test]
fn collisions_and_corrupt_backups_fail_closed() -> Result<()> {
    let f = fixture()?;
    let id = f.id()?;
    let db = storage::open(&f.home, true)?;
    db.execute(
        "INSERT INTO owned VALUES(4,'Other','Tab','different','new item',1,'file')",
        [],
    )?;
    assert!(
        f.apply(&id)
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("owned")
    );
    assert_eq!(scalar(&db, "SELECT count(*) FROM builds")?, 0);
    assert_eq!(
        scalar(&db, "SELECT count(*) FROM owned WHERE raw='new item'")?,
        1
    );
    assert_eq!(scalar(&db, "SELECT count(*) FROM migration_runs")?, 0);
    let file = f.backup(&id).join("optimizer.sqlite3");
    fs::write(file, b"invalid")?;
    assert_eq!(f.status()?["backups"][0]["verified"], false);
    assert!(
        f.resume(&id)
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("fingerprint mismatch")
    );
    assert!(f.resume("../no").run(&f.home).is_err());
    assert!(f.apply(&id).run(&f.home).is_err());
    assert_eq!(scalar(&db, "SELECT count(*) FROM builds")?, 0);
    Ok(())
}

#[test]
fn no_cross_owner_payment_and_later_edits_protect_legacy_undo() -> Result<()> {
    let f = fixture()?;
    f.live
        .execute_batch("ROLLBACK;UPDATE loot_spend SET after_id=20;")?;
    assert!(
        f.preview()
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("incompatible versions")
    );
    assert!(!f.home.exists());
    f.live.execute_batch("UPDATE loot_spend SET after_id=16;
        UPDATE searches SET payload=json_set(payload,'$.listings[1].trade_url','https://invalid.example/path','$.listings[1].status','online');")?;
    let id = f.id()?;
    let result = f.apply(&id).run(&f.home)?;
    assert!(
        result["report"]["warnings"]
            .to_string()
            .contains("Instant Buyout")
    );
    let mut db = storage::open(&f.home, true)?;
    let s = snapshots::require(&db, L, N)?;
    let p = plans::get(&db, &s, "maps")?;
    assert!(p.requires_link());
    assert!(p.listings[1].issue(L, true).is_some());
    assert!(!p.display()?.to_string().contains("invalid.example"));
    assert!(s.undo);
    let next = snapshots::report(&mut db, &s, "Ring 1", Some(Some(RING)), storage::now())?;
    assert!(!next.undo);
    assert!(snapshots::undo(&mut db, L, N, s.revision, &Selection::default().ticket()).is_err());
    let saved = snapshots::require(&db, L, N)?;
    assert!(saved.current_xml()?.contains("Trial Band"));
    Ok(())
}
#[test]
fn no_source_side_effects_on_pending_rollback_or_duplicate_legacy_id() -> Result<()> {
    let f = fixture()?;
    f.live.execute_batch(
        "ROLLBACK;UPDATE searches SET payload=json_set(payload,'$.listings[1].id','glove');",
    )?;
    let before = f.inspect()?;
    assert!(
        f.preview()
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("Duplicate")
    );
    let rollback = f.source().join("assistant.sqlite3-journal");
    fs::write(&rollback, b"pending transaction")?;
    assert!(
        f.preview()
            .run(&f.home)
            .unwrap_err()
            .to_string()
            .contains("recovery")
    );
    assert_eq!(fs::read(rollback)?, b"pending transaction");
    assert_eq!(f.inspect()?, before);
    assert!(!f.home.exists());
    Ok(())
}

#[test]
fn old_level_attribute_without_manual_report_survives_import_and_undo() -> Result<()> {
    let f = fixture()?;
    f.live.execute_batch("ROLLBACK")?;
    let read = |sql: &str| -> Result<Value> {
        let v: String = f.live.query_row(sql, [L], |r| r.get(0))?;
        Ok(serde_json::from_str(&v)?)
    };
    let mut current = read("SELECT state FROM characters WHERE league=?")?;
    current.as_object_mut().unwrap().remove("manual_level");
    let later = "2026-03-20T14:00:00+00:00";
    current["updated"] = json!(later);
    let mut old = read("SELECT previous FROM build_restore WHERE league=?")?;
    old["build"]["level"] = json!("17");
    old["updated"] = json!(later);
    f.live.execute(
        "UPDATE characters SET state=? WHERE league=?",
        params![current.to_string(), L],
    )?;
    f.live.execute(
        "UPDATE build_restore SET previous=?,applied=? WHERE league=?",
        params![old.to_string(), characters::revision(&current)?, L],
    )?;
    let id = f.id()?;
    f.apply(&id).run(&f.home)?;
    let mut db = storage::open(&f.home, true)?;
    let current = snapshots::require(&db, L, N)?;
    assert_eq!(Layout::from_xml(&current.current_xml()?)?.level, 65);
    let previous = snapshots::undo(
        &mut db,
        L,
        N,
        current.revision,
        &Selection::default().ticket(),
    )?;
    assert_eq!(Layout::from_xml(&previous.current_xml()?)?.level, 17);
    for (_, state) in [("before", current), ("after", previous)] {
        assert_eq!(
            state.level_report.unwrap().reported,
            storage::parse_time(later)?
        )
    }
    Ok(())
}

#[test]
fn sensitive_free_text_is_absent_from_native_rows_and_backup() -> Result<()> {
    let f = fixture()?;
    f.live.execute_batch("ROLLBACK")?;
    f.live.execute(
        "UPDATE loot_versions SET details=json_set(details,'$.reason',?,'$.rule_id',?) WHERE id=20",
        params![
            format!("Authorization: Bearer {SECRET}"),
            format!("session_token={SECRET}")
        ],
    )?;
    let values = json!([
        format!("header Bearer {SECRET}"),
        format!("{{\"session_id\":\"{SECRET}\"}}"),
        format!("Cookie: sid={SECRET}"),
        format!("C:/Users/{SECRET}/client.xml"),
        "ordinary text"
    ]);
    f.live
        .execute("UPDATE history SET changes=?", [values.to_string()])?;
    let id = f.id()?;
    f.apply(&id).run(&f.home)?;
    let db = storage::open(&f.home, false)?;
    let d = history::get(&db, L, N, 20, false)?;
    assert!(!d.reason.contains(SECRET) && !d.rule_id.contains(SECRET));
    for path in [
        storage::database(&f.home),
        f.backup(&id).join("optimizer.sqlite3"),
    ] {
        let bytes = fs::read(path)?;
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("ordinary text"));
        assert!(!text.contains(SECRET));
    }
    Ok(())
}

#[test]
fn rehearsal_and_restore_require_prior_purchase_in_the_same_league() -> Result<()> {
    let f = fixture()?;
    f.live.execute_batch("ROLLBACK")?;
    let mut previous: Value = serde_json::from_str(&f.live.query_row(
        "SELECT previous FROM build_restore",
        [],
        |r| r.get::<_, String>(0),
    )?)?;
    previous["gear"]["Gloves"] = json!({"raw":GLOVE});
    previous["pasted"] = previous["gear"].clone();
    previous["reported_slots"]["Gloves"] =
        json!({"source":"purchase","reported_at":TIME,"purchase_id":73});
    f.live.execute(
        "UPDATE build_restore SET previous=?",
        [previous.to_string()],
    )?;
    assert!(f.id().unwrap_err().to_string().contains("receipt"));
    f.live.execute("INSERT INTO purchases SELECT 73,name,'Second',label,listing_id,fingerprint,item,ask,paid,observed,recorded,available,current_item FROM purchases WHERE id=19",[])?;
    assert!(f.id().unwrap_err().to_string().contains("receipt"));
    previous["reported_slots"]["Gloves"]["purchase_id"] = json!(19);
    f.live.execute(
        "UPDATE build_restore SET previous=?",
        [previous.to_string()],
    )?;
    let id = f.id()?;
    f.apply(&id).run(&f.home)?;
    let mut db = storage::open(&f.home, true)?;
    db.execute("UPDATE legacy_records SET data=json_set(data,'$.manual_items[0][6]',73) WHERE kind='undo_edits'",[])?;
    assert!(snapshots::undo(&mut db, L, N, 1, &Selection::default().ticket()).is_err());
    let saved = snapshots::require(&db, L, N)?;
    assert!(saved.undo);
    assert_eq!(saved.reported["Gloves"].receipt, Some(19));
    Ok(())
}

#[test]
fn bearer_header_detection_distinguishes_game_descriptions() {
    for plain in [
        "Plague Bearer Grants {0}% increased Movement Speed",
        "Plague Bearer deals Damage",
        "Plague Bearer Buff grants increased Effect",
    ] {
        assert!(!protected_string(plain));
    }
    for private in [
        "Bearer abc",
        "Authorization: Bearer abc",
        "header Bearer xyz",
        "prefix bearer token56789",
    ] {
        assert!(protected_string(private));
    }
}
