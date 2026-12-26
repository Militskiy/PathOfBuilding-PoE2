use super::{drops::Input, json_text};
use crate::{
    account::{Account, Cancel, Member},
    build,
    engine::Runtime,
    gear, input,
    item::hash,
    snapshots::{self, Preview, Selection},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use clap::Args;
use serde_json::{Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Args)]
pub struct Characters {
    #[arg(long)]
    pub league: Option<String>,
}
impl Characters {
    pub fn call(self, home: &Path) -> Result<String> {
        let db = storage::open(home, false)?;
        let leagues = if let Some(name) = self.league {
            vec![name]
        } else {
            storage::leagues(&db)?
        };
        let mut out = vec![];
        for league in leagues {
            out.extend(snapshots::list(&db, &league)?)
        }
        json_text(&out)
    }
}
#[derive(Debug, Args)]
pub struct Session {
    /// Start a temporary system-browser sign-in for a roster only.
    #[arg(long)]
    pub authorize: bool,
    /// Use the saved desktop login to check the first N previews. Never save or print character data.
    #[arg(long, conflicts_with = "authorize", value_parser = clap::value_parser!(u8).range(1..=5))]
    pub check_previews: Option<u8>,
}
impl Session {
    pub fn call(self, home: &Path) -> Result<String> {
        if let Some(count) = self.check_previews {
            let account = Account::desktop(home);
            if let Some(issue) = account.credential_problem() {
                return Err(issue.into());
            }
            ensure!(account.remembered(), "Sign in from Upgrade Check first.");
            let roster = account.roster()?;
            let runtime = Runtime::default();
            let mut checks = vec![];
            for (index, member) in roster.members.iter().take(usize::from(count)).enumerate() {
                let started = std::time::Instant::now();
                let result = runtime.run(home, |worker| {
                    snapshots::download(&account, member, None, worker)
                });
                let ms = started.elapsed().as_millis();
                match result {
                    Ok(_) => checks.push(json!({"position":index+1,"preview":true,"ms":ms})),
                    Err(error) => {
                        if error.is::<snapshots::TreeGap>() {
                            checks.push(json!({"position":index+1,"preview":false,"read_only":true,"ms":ms,"reason":"Passive allocations missing in the calculator tree."}));
                            continue;
                        }
                        let failure = error.downcast_ref::<crate::account::Failure>();
                        let stop = failure.is_some_and(|f| {
                            !matches!(
                                f,
                                crate::account::Failure::CharacterField { .. }
                                    | crate::account::Failure::UnsupportedSquire
                            )
                        });
                        // A Lua error or a parser diagnostic can contain private text.
                        // Report only a recognized category, never its original contents.
                        let reason = failure.map(|f| f.to_string()).unwrap_or_else(|| {
                            let detail = error.to_string().to_ascii_lowercase();
                            [
                                "skill group name",
                                "skill group size",
                                "skill group support identity",
                                "skill group level",
                                "skill group quality",
                                "skill group extra",
                                "skill group item level",
                                "skill group passive level",
                                "skill group generated level",
                                "skill group corrupt level",
                                "skill group base level",
                                "skill group active level",
                                "skill group active quality",
                                "skill group order",
                                "equipment rune",
                                "specialised passives",
                                "selected weapon set mismatch",
                                "invalid calculated output",
                                "required item",
                                "unexpected retained passive",
                                "weapon-set passive",
                                "unrecognised gems",
                                "tree version lacks a passive",
                                "pob2 build review",
                                "rune was skipped",
                                "lua item import",
                                "lua gem import",
                                "lua tree import",
                                "lua calculation",
                                "lua import",
                                "xml validation",
                                "weapon set",
                                "jewel",
                                "skill group",
                                "skill level",
                                "selected skill",
                                "skipped passive allocations",
                                "unallocated passive",
                                "missing passive override",
                                "unsupported passive choice",
                                "passive",
                                "quest",
                                "class or level",
                                "equipped item",
                                "calculation changed",
                                "could not process",
                                "rune slots",
                            ]
                            .into_iter()
                            .find(|k| detail.contains(k))
                            .map(|k| format!("PoB2 verification failed ({k})."))
                            .unwrap_or_else(|| "PoB2 could not verify the imported build.".into())
                        });
                        checks.push(
                            json!({"position":index+1,"preview":false,"ms":ms,"reason":reason}),
                        );
                        if stop {
                            break;
                        }
                    }
                }
            }
            return json_text(&json!({"checks": checks,"saved":false}));
        }
        let account = Account::local(home);
        if self.authorize {
            let list = account.link(&Cancel::default())?;
            account.sign_out()?;
            return json_text(&list);
        }
        json_text(
            &json!({"available":account.available(),"scope":"account:characters","persistence":"memory only","linked":false,"action":"Upgrade Check → Add character → Sign in with Path of Exile"}),
        )
    }
}
#[derive(Clone, Debug, Args)]
pub struct Who {
    pub character: String,
    #[arg(long)]
    pub league: String,
}
impl Who {
    pub fn read(&self, home: &Path) -> Result<snapshots::Snapshot> {
        snapshots::require(&storage::open(home, false)?, &self.league, &self.character)
    }
}
#[derive(Debug, Args)]
pub struct FileBuild {
    #[command(flatten)]
    pub who: Who,
    pub build: Option<PathBuf>,
    #[arg(long)]
    pub new_only: bool,
    #[arg(long)]
    pub set: Option<String>,
    #[arg(long)]
    pub estimates: bool,
    #[arg(long)]
    pub passives: Option<PathBuf>,
}
#[derive(Debug, Args)]
pub struct BuildSync {
    #[command(flatten)]
    pub who: Who,
    #[arg(long, group = "source")]
    pub file: Option<PathBuf>,
    #[arg(long, group = "source")]
    pub stdin: bool,
    #[arg(long, group = "source")]
    pub undo: bool,
    #[arg(long)]
    pub apply: Option<String>,
    #[arg(long)]
    pub new_only: bool,
    #[arg(long)]
    pub estimates: bool,
}
pub fn decode(text: &str) -> Result<String> {
    let s = text.trim().trim_start_matches('\u{feff}');
    if s.starts_with('<') {
        build::parse(s)?;
        return Ok(s.into());
    }
    ensure!(s.len() <= 12_000_000, "Build code is too large");
    let bytes = URL_SAFE_NO_PAD
        .decode(s)
        .or_else(|_| URL_SAFE.decode(s))
        .context("Supply PoB2 XML or a compressed PoB2 build code")?;
    let mut decoded = String::new();
    flate2::read::ZlibDecoder::new(bytes.as_slice())
        .take(build::MAX_XML as u64 + 1)
        .read_to_string(&mut decoded)
        .context("Not a valid compressed build code")?;
    build::parse(&decoded)?;
    Ok(decoded)
}
fn save(home: &Path, p: &Preview, account: Option<&Account>, now: i64) -> Result<String> {
    let saved = snapshots::save_current(home, p, account, &Selection::default().ticket(), now)?;
    json_text(
        &json!({"status":if saved.duplicate{"unchanged"}else{"updated"},"character":saved.snapshot.summary()?,"totals":saved.snapshot.body.totals}),
    )
}
fn local_preview(
    home: &Path,
    who: &Who,
    input: &str,
    new_only: bool,
    estimates: bool,
) -> Result<Preview> {
    let db = storage::open(home, false)?;
    let old = snapshots::get(&db, &who.league, &who.character)?;
    ensure!(
        !new_only || old.is_none(),
        "This character is already saved"
    );
    let xml = decode(input)?;
    if estimates {
        return snapshots::local(&who.league, &who.character, old.as_ref(), &xml, None);
    }
    Runtime::default().run(home, |worker| {
        snapshots::local(
            &who.league,
            &who.character,
            old.as_ref(),
            &xml,
            Some(worker),
        )
    })
}
impl FileBuild {
    pub fn call(self, home: &Path, now: i64) -> Result<String> {
        let path = if let Some(path) = self.build {
            path
        } else {
            let mut matching = exports(home, None)?.into_iter().filter(|p| {
                p.file_stem()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| caseless::default_caseless_match_str(v, &self.who.character))
            });
            let one = matching
                .next()
                .context("No matching export in imports. Specify an XML file.")?;
            ensure!(
                matching.next().is_none(),
                "Multiple matching exports. Specify one file."
            );
            one
        };
        let mut xml = decode(&input::read_text(&path, 12_000_000)?)?;
        if let Some(set) = self.set {
            let mut doc = build::parse(&xml)?;
            let items = doc.get_mut_child("Items").unwrap();
            let matches = build::children(items, "ItemSet")
                .filter(|s| {
                    build::attr(s, "id") == Some(&set) || build::attr(s, "title") == Some(&set)
                })
                .filter_map(|s| build::attr(s, "id").map(str::to_owned))
                .collect::<Vec<_>>();
            ensure!(
                matches.len() == 1,
                "Select one item set by ID or unique title"
            );
            build::set(items, "activeItemSet", &matches[0]);
            xml = build::encode(&doc)?;
        }
        let names = if let Some(file) = self.passives {
            let names = serde_json::from_str::<std::collections::BTreeMap<u32, String>>(
                &input::read_text(&file, 1_000_000)?,
            )?;
            ensure!(
                names
                    .values()
                    .all(|s| s.len() <= 256 && !s.chars().any(char::is_control)),
                "Invalid passive labels"
            );
            Some(names)
        } else {
            None
        };
        let mut p = local_preview(home, &self.who, &xml, self.new_only, self.estimates)?;
        p.passive_labels = names;
        save(home, &p, None, now)
    }
}
fn receipt(p: &Preview) -> String {
    hash(
        &json!([
            p.league,
            p.name,
            p.previous,
            p.body.digest,
            p.body.origin,
            p.body
                .totals
                .as_ref()
                .and_then(|s| s.provenance.as_ref())
                .map(|v| &v.engine_hash)
        ])
        .to_string(),
    )
}
impl BuildSync {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        if self.undo {
            ensure!(
                self.apply.is_none() && !self.new_only,
                "Undo cannot apply a new import"
            );
            let s = self.who.read(home)?;
            let restored = snapshots::undo(
                &mut storage::open(home, true)?,
                &s.league,
                &s.name,
                s.revision,
                &Selection::default().ticket(),
            )?;
            return json_text(&json!({"status":"restored","character":restored.summary()?}));
        }
        let text = if self.stdin {
            let mut text = String::new();
            std::io::stdin()
                .take(12_000_001)
                .read_to_string(&mut text)?;
            ensure!(text.len() <= 12_000_000, "Supplied build is too large");
            text
        } else {
            input::read_text(
                &self.file.context("Choose --file, --stdin or --undo")?,
                12_000_000,
            )?
        };
        let p = if text.trim_start().starts_with('{') {
            let saved = snapshots::get(
                &storage::open(home, false)?,
                &self.who.league,
                &self.who.character,
            )?;
            ensure!(
                !self.new_only || saved.is_none(),
                "This character is already saved"
            );
            fixture(home, &self.who, &text, saved.as_ref())?
        } else {
            local_preview(home, &self.who, &text, self.new_only, self.estimates)?
        };
        if let Some(expected) = self.apply {
            ensure!(
                receipt(&p) == expected,
                "The preview changed. Check the latest copy before applying it."
            );
            return save(home, &p, None, at);
        }
        json_text(
            &json!({"status":"preview","character":p.summary()?,"totals":p.body.totals,"receipt":receipt(&p)}),
        )
    }
}
fn fixture(
    home: &Path,
    who: &Who,
    text: &str,
    old: Option<&snapshots::Snapshot>,
) -> Result<Preview> {
    let mut response: Value = crate::trade::strict_json(text.as_bytes())?;
    if response.get("character").is_none() {
        response = json!({"character":response})
    }
    let member = Member::parse(&hash("synthetic-offline-profile"), &response["character"])?;
    ensure!(
        member.name == who.character && member.league == who.league,
        "Fixture identity does not match"
    );
    Runtime::default().run(home, |w| snapshots::synthetic(&member, response, old, w))
}
#[derive(Debug, Args)]
pub struct Sync {
    #[command(flatten)]
    pub who: Who,
    #[arg(long)]
    pub preview: bool,
    #[arg(long, group = "transport")]
    pub fixture: Option<PathBuf>,
    #[arg(long, group = "transport")]
    pub file: Option<PathBuf>,
    #[arg(long, group = "transport")]
    pub authorize: bool,
    #[arg(long,value_parser=["account","full","local"])]
    pub source: Option<String>,
}
impl Sync {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let old = snapshots::get(
            &storage::open(home, false)?,
            &self.who.league,
            &self.who.character,
        )?;
        let account = Account::local(home);
        let preview = if let Some(file) = self.file {
            ensure!(
                self.source.as_deref().is_none_or(|s| s == "local"),
                "Use --source local for a supplied file"
            );
            local_preview(
                home,
                &self.who,
                &input::read_text(&file, 12_000_000)?,
                false,
                false,
            )?
        } else if let Some(file) = self.fixture {
            fixture(
                home,
                &self.who,
                &input::read_text(&file, 4 * 1024 * 1024)?,
                old.as_ref(),
            )?
        } else if self.authorize && self.source.as_deref() != Some("local") {
            ensure!(
                self.preview
                    || old
                        .as_ref()
                        .is_some_and(|s| s.body.origin == snapshots::Origin::Official),
                "Preview and save the first build in Upgrade Check before using command-line refresh"
            );
            let roster = account.link(&Cancel::default())?;
            let selected = roster
                .members
                .into_iter()
                .find(|m| m.name == self.who.character && m.league == self.who.league)
                .context("Selected character not found in the linked roster")?;
            Runtime::default().run(home, |w| {
                snapshots::download(&account, &selected, old.as_ref(), w)
            })?
        } else {
            bail!(
                "Use Upgrade Check for linked sync, --authorize for explicit consent or --fixture for synthetic data. Use build-sync for a local file."
            )
        };
        if self.preview {
            return json_text(
                &json!({"status":"preview","character":preview.summary()?,"totals":preview.body.totals}),
            );
        }
        save(home, &preview, Some(&account), at)
    }
}
#[derive(Debug, Args)]
pub struct Sim {
    #[command(flatten)]
    pub who: Who,
    #[arg(long)]
    pub skill: Option<String>,
    /// Compatibility switch. Every calculation uses the saved snapshot.
    #[arg(long = "cached")]
    pub _cached: bool,
}
impl Sim {
    pub fn call(self, home: &Path) -> Result<String> {
        let saved = self.who.read(home)?;
        ensure!(
            saved.body.origin != snapshots::Origin::Manual,
            "Sync a complete character before simulating"
        );
        let xml = build::variant(
            &saved.current_xml()?,
            &build::Changes::new(),
            self.skill.as_deref(),
            None,
        )?;
        let result = Runtime::default().run(home, |worker| worker.calculate(vec![xml]))?;
        json_text(&result)
    }
}
#[derive(Debug, Args)]
pub struct Check {
    #[command(flatten)]
    pub sim: Sim,
    #[command(flatten)]
    pub input: Input,
    #[arg(long)]
    pub estimates: bool,
    #[arg(long)]
    pub table: bool,
}
impl Check {
    pub fn call(self, home: &Path, at: i64) -> Result<String> {
        let saved = self.sim.who.read(home)?;
        let last = self.input.last;
        let result = gear::Check {
            source: self.input.source(false)?,
            last,
            skill: self.sim.skill,
            estimates: self.estimates,
        }
        .run(home, &saved, &Runtime::default(), at)?;
        if self.table {
            return Ok(result.table(at).markdown());
        }
        json_text(&result)
    }
}

#[derive(Debug, Args)]
#[command(group=clap::ArgGroup::new("bookmark").required(true).args(["stdin","clear"])) ]
pub struct Page {
    #[command(flatten)]
    who: Who,
    #[arg(long)]
    stdin: bool,
    #[arg(long)]
    clear: bool,
}
impl Page {
    pub fn call(self, home: &Path) -> Result<String> {
        let mut text = String::new();
        if self.stdin {
            std::io::stdin().take(2049).read_to_string(&mut text)?;
            ensure!(text.len() <= 2048, "The bookmark is too long");
        }
        let mut db = storage::open(home, true)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        snapshots::bookmark::set(
            &tx,
            &self.who.league,
            &self.who.character,
            self.stdin.then(|| text.trim()),
        )?;
        tx.commit()?;
        json_text(&json!({"saved":!self.clear}))
    }
}
/// Inventory only. Never search an installed application, read settings, or
/// follow directory junctions. Only sync opens one selected XML export.
pub(super) fn exports(home: &Path, folder: Option<&Path>) -> Result<Vec<PathBuf>> {
    let base = home.join("imports");
    let start = folder.unwrap_or(&base);
    if folder.is_none() && !start.try_exists()? {
        return Ok(vec![]);
    }
    let start = std::path::absolute(start)?;
    let mut paths = Vec::new();
    let mut pending = vec![start.clone()];
    let mut seen = 0_u32;
    while let Some(path) = pending.pop() {
        seen += 1;
        ensure!(seen <= 100_000, "Choose a smaller folder of XML exports");
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
        }
        if meta.is_dir() {
            for entry in std::fs::read_dir(path)? {
                ensure!(
                    pending.len() < 100_000,
                    "Choose a smaller folder of XML exports"
                );
                pending.push(entry?.path());
            }
        } else if path == start {
            bail!("Choose a folder for builds, or supply an export to sync");
        } else if meta.is_file()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("xml"))
        {
            paths.push(path)
        }
    }
    paths.sort();
    Ok(paths)
}
