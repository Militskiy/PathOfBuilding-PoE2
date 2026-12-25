use super::*;
use crate::{account::Registration, pack::digest, trade};
use reqwest::{blocking::Client, redirect::Policy};
use std::{fs, io::Read, time::Duration};
use tempfile::{NamedTempFile, tempdir};

const ROOT: &str = "https://repoe-fork.github.io/poe2/";
const FILES: [&str; 7] = [
    "base_items",
    "mods",
    "mods_by_base",
    "stat_translations/stat_descriptions",
    "augments",
    "uniques",
    "skills",
];
const MAX: usize = 64 << 20;

fn get(client: &Client, path: &str, max: usize) -> Result<Vec<u8>> {
    let response = client
        .get(format!("{ROOT}{path}"))
        .send()
        .map_err(|_| anyhow::anyhow!("RePoE unavailable"))?;
    ensure!(
        response.status() == 200,
        "RePoE returned HTTP {}. Try later.",
        response.status().as_u16()
    );
    let mut bytes = vec![];
    response.take(max as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= max,
        "Invalid RePoE file length"
    );
    Ok(bytes)
}
fn version(client: &Client) -> Result<String> {
    let bytes = get(client, "", 256 << 10)?;
    let re = Regex::new(r"PoE2 version ([\d.]+)</title>")?;
    let tag = re
        .captures(std::str::from_utf8(&bytes)?)
        .context("Unknown RePoE release")?;
    Ok(tag[1].to_owned())
}
/// This is the only network path for the catalog. A failed transfer cannot
/// change the installed file. No account data or player settings are read.
pub fn download(home: &Path) -> Result<Value> {
    let client = Client::builder()
        .user_agent(Registration::fork().user_agent())
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(90))
        .build()?;
    let dir = tempdir()?;
    let tag = version(&client)?;
    for file in FILES {
        let data = get(&client, &format!("{file}.min.json"), MAX)?;
        let name = file.rsplit('/').next().unwrap();
        fs::write(dir.path().join(format!("{name}.json")), data)?;
    }
    ensure!(
        version(&client)? == tag,
        "Catalog updated during transfer. Try again."
    );
    fs::write(
        dir.path().join("source.json"),
        serde_json::to_vec(&json!({"version":tag}))?,
    )?;
    index(home, dir.path())
}
fn object(data: &Value) -> Result<&serde_json::Map<String, Value>> {
    data.as_object().context("Expected a catalog object")
}
fn records(
    db: &Connection,
    kind: &str,
    data: &Value,
    names: &mut BTreeMap<String, String>,
) -> Result<()> {
    let mut insert = db.prepare_cached("INSERT INTO records(kind,id,name,data) VALUES(?,?,?,?)")?;
    let values = object(data)?;
    ensure!(!values.is_empty(), "Missing catalog records");
    for (id, v) in values {
        ensure!(!id.is_empty() && v.is_object(), "Invalid catalog entry");
        let label = v["name"].as_str().filter(|n| !n.is_empty()).or_else(|| {
            v.pointer("/active_skill/display_name")
                .and_then(Value::as_str)
        });
        let name = match kind {
            "base" => {
                let n = label.unwrap_or("");
                if !n.is_empty() {
                    names.insert(id.clone(), n.to_owned());
                }
                n
            }
            "modifier" => label.unwrap_or(""),
            "augments" => names.get(id).map(String::as_str).or(label).unwrap_or(id),
            _ => label.unwrap_or(id),
        };
        insert.execute(params![kind, id, name, serde_json::to_string(v)?])?;
    }
    Ok(())
}
fn pools(db: &Connection, data: &Value) -> Result<()> {
    let mut add_base = db.prepare_cached("INSERT INTO pools VALUES(?,?)")?;
    let mut add_mod = db.prepare_cached("INSERT INTO affixes VALUES(?,?,?,?,?,?)")?;
    let mut pool = 0u32;
    for variants in object(data)?.values() {
        for group in object(variants)?.values() {
            pool += 1;
            for k in group["bases"]
                .as_array()
                .context("No base IDs in catalog pool")?
            {
                add_base.execute(params![k.as_str().context("Invalid base key")?, pool])?;
            }
            let mods = object(&group["mods"])?;
            for kind in ["prefix", "suffix"] {
                let Some(families) = mods.get(kind) else {
                    continue;
                };
                for (family, entries) in object(families)? {
                    let ids: BTreeMap<String, u32> = serde_json::from_value(entries.clone())?;
                    let mut levels: Vec<_> = ids.values().copied().collect();
                    levels.sort();
                    levels.dedup();
                    for (id, level) in ids {
                        let tier = levels.binary_search(&level).unwrap() + 1;
                        add_mod.execute(params![pool, kind, family, id, level, tier as i64])?;
                    }
                }
            }
        }
    }
    let missing: i64 = db.query_row(
        "SELECT count(*) FROM affixes a LEFT JOIN records r ON r.kind='modifier' AND a.id=r.id
        WHERE r.id IS NULL OR coalesce(json_type(r.data,'$.groups'),'missing')!='array'",
        [],
        |r| r.get(0),
    )?;
    ensure!(missing == 0, "Missing or invalid affix definitions");
    Ok(())
}
fn load(source: &Path, name: &str, hashes: &mut BTreeMap<String, String>) -> Result<Value> {
    let raw = read_bounded(&source.join(format!("{name}.json")), MAX)?;
    hashes.insert(name.into(), digest(&raw));
    trade::strict_json(raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&raw))
        .context("Invalid catalog JSON")
}
fn build(db: &mut Connection, source: &Path) -> Result<()> {
    let mut hashes = BTreeMap::new();
    let source_data = load(source, "source", &mut hashes)?;
    let version = source_data["version"]
        .as_str()
        .context("Missing catalog version")?;
    ensure!(
        !version.is_empty()
            && version.len() <= 64
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
        "Invalid catalog version"
    );
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    let mut names = BTreeMap::new();
    for (file, kind) in [
        ("base_items", "base"),
        ("mods", "modifier"),
        ("uniques", "uniques"),
        ("augments", "augments"),
        ("skills", "skills"),
    ] {
        records(
            &tx,
            kind,
            &load(source, file, &mut hashes).with_context(|| format!("Read {file}"))?,
            &mut names,
        )?;
    }
    pools(&tx, &load(source, "mods_by_base", &mut hashes)?)?;
    {
        let stats = load(source, "stat_descriptions", &mut hashes)?;
        let mut insert = tx.prepare_cached("INSERT INTO records VALUES('stat',?,?,?)")?;
        let stats = stats.as_array().context("Missing stat descriptions")?;
        ensure!(!stats.is_empty(), "No stat descriptions");
        for (i, stat) in stats.iter().enumerate() {
            let ids: Vec<String> = serde_json::from_value(stat["ids"].clone())?;
            insert.execute(params![
                i.to_string(),
                ids.join(", "),
                serde_json::to_string(stat)?
            ])?;
        }
    }
    tx.execute(
        "INSERT INTO records VALUES('source','repoe',?,?)",
        params![
            version,
            serde_json::to_string(&json!({"version":version,"source":ROOT,"sha256":hashes}))?
        ],
    )?;
    tx.commit()?;
    Ok(())
}
pub fn index(home: &Path, source: &Path) -> Result<Value> {
    let mut target = path(home);
    let parent = home.join("v1");
    fs::create_dir_all(&parent)?;
    if target.try_exists()? && read(&target).is_err() {
        target = parent.join("catalog.recovered.sqlite3");
        ensure!(
            !target.try_exists()?,
            "Both catalog locations are occupied. Move the unreadable recovered catalog aside and retry."
        );
    }
    let temp = NamedTempFile::new_in(parent)?;
    {
        let mut db = Connection::open(temp.path())?;
        build(&mut db, source)?;
        db.close().map_err(|(_, err)| err)?;
    }
    let info = {
        let db = read(temp.path())?;
        let check: String = db.pragma_query_value(None, "quick_check", |r| r.get(0))?;
        let info = summary(&db)?;
        ensure!(
            check == "ok"
                && info["affixes"].as_u64().unwrap_or_default() > 0
                && info["craftable"].as_u64().unwrap_or_default() > 0,
            "Incomplete game catalog"
        );
        info
    };
    temp.as_file().sync_all()?;
    temp.persist(&target)
        .context("Could not activate catalog. Close active catalog readers and retry.")?;
    Ok(info)
}
