//! Explicit release checks only. Each run creates a private copy outside the
//! checkout and starts the verified program with no developer environment.
#![cfg(windows)]
use anyhow::{Context, Result, bail, ensure};
use pob2_optimizer::{
    pack::{self, digest, read_bounded},
    release::manifest::*,
    storage,
};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Instant,
};
#[path = "common/window.rs"]
mod window;

struct Install {
    _temp: tempfile::TempDir,
    folder: PathBuf,
    home: PathBuf,
    source: Manifest,
}
impl Install {
    fn clean() -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("PoE2 release test Ω ")
            .tempdir()?;
        let root = dir.path();
        ensure!(
            !root
                .canonicalize()?
                .starts_with(env::current_dir()?.canonicalize()?),
            "Choose TEMP outside the checkout"
        );
        let folder = root.join("PoE2 Optimizer");
        let home = root.join("Practice");
        fs::create_dir(&home)?;
        let source = copy_verified(&folder, "POB2_TEST_RELEASE")?;
        Ok(Self {
            folder,
            home,
            source,
            _temp: dir,
        })
    }
    fn exe(&self) -> PathBuf {
        self.folder.join(PROGRAM)
    }
    fn environment(&self) -> Result<Vec<(&'static str, PathBuf)>> {
        let win = PathBuf::from(env::var_os("SystemRoot").context("Missing Windows root")?);
        Ok(vec![
            ("APPDATA", self.home.clone()),
            ("LOCALAPPDATA", self.home.clone()),
            ("PATH", win.join("System32")),
            ("SystemRoot", win.clone()),
            ("TEMP", self.home.clone()),
            ("TMP", self.home.clone()),
            ("USERPROFILE", self.home.clone()),
            ("WINDIR", win),
        ])
    }
    fn command(&self, args: &[&str]) -> Result<Output> {
        let output = Command::new(self.exe())
            .current_dir(&self.home)
            .env_clear()
            .envs(self.environment()?)
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .output()?;
        let mut bytes = output.stderr.clone();
        bytes.extend(&output.stdout);
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        for forbidden in [
            "access_token",
            "refresh_token",
            "client_secret",
            "?code=",
            "poesessid",
            "fixture-code",
            "bearer ",
        ] {
            ensure!(
                !text.contains(forbidden),
                "Unexpected private value in portable output"
            )
        }
        Ok(output)
    }
    fn call(&self, args: &[&str]) -> Result<Value> {
        let out = self.command(args)?;
        ensure!(
            out.status.success(),
            "{} failed. {}",
            args[0],
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    }
    fn reject(&self, args: &[&str]) -> Result<()> {
        if self.command(args)?.status.success() {
            bail!("{} accepted invalid input", args[0]);
        }
        Ok(())
    }
    fn verify(&self, version: &str, calculator: &str) -> Result<()> {
        let v = self.call(&["updates", "verify"])?;
        ensure!(
            v["application"] == version
                && v["native_manifest"] == true
                && v["engine"]["revision"]["version"] == calculator,
            "Unexpected installed pair"
        );
        let life = v["result"]["life"].as_array().context("Missing swap")?;
        ensure!(
            life.iter().map(Value::as_f64).collect::<Vec<_>>()
                == [Some(71.), Some(101.), Some(71.)]
                && v["result"]["other"] == "Spark",
            "Bad sample"
        );
        println!("Verified {version} with PoB2 {calculator}, 71 / 101 / 71 life and Spark");
        Ok(())
    }
    fn version(&self) -> &str {
        self.source.application.as_deref().unwrap()
    }
    fn pages(&self, version: &str) -> Result<bool> {
        let info = self.call(&["desktop-info"])?;
        let pages = info["pages"].as_array().context("Missing native pages")?;
        let original = [
            "Quick Loot",
            "Upgrade Check",
            "Loot History",
            "Unique Prices",
            "Crafting Bases",
            "Currency Exchange",
            "Market Cache",
        ];
        let planner = !matches!(version, "0.1.0" | "0.1.1" | "0.1.2");
        let account = planner && !matches!(version, "0.1.3" | "0.1.4");
        ensure!(
            info["version"] == version
                && info["database"] == "ok"
                && info["engine"]["started"] == false
                && pages.len() == original.len() + usize::from(planner) + usize::from(account)
                && original.iter().zip(pages).all(|(name, p)| p == *name)
                && (!planner || pages[7] == "Crafting")
                && (!account || pages[8] == "Account"),
            "Unexpected native desktop inventory"
        );
        Ok(planner)
    }
    fn check_planner(&self) -> Result<()> {
        let boots = self.call(&[
            "plan-craft",
            "--league",
            "Practice",
            "--example",
            "boots",
            "--example-prices",
            "--compare-saved",
            "Example",
        ])?;
        let cost = &boots["proof"]["selected"]["worst"]["consumed"];
        ensure!(
            boots["proof"]["status"] == "Guaranteed"
                && cost["ex"] == 6.
                && cost["div"] == 0.06
                && boots["comparison"]["engine_version"] == self.source.engine.version
                && boots["comparison"]["rows"]
                    .as_array()
                    .is_some_and(|rows| !rows.is_empty()),
            "Packaged proof, price or optional build comparison failed"
        );
        let start = Instant::now();
        let rehearsal = self.call(&[
            "plan-craft",
            "--league",
            "Conquerors of Wraeclast",
            "--example",
            "sword82",
            "--risk",
            "--rehearse",
            "--snapshot-prices",
        ])?;
        let paths = &rehearsal["rehearsal"]["primary"];
        ensure!(
            paths["trials"] == 10000
                && paths["reasons"]["Preview"] == 7064
                && paths.get("consumed").is_some_and(Value::is_null)
                && rehearsal["progress"]["receipts"]
                    .as_array()
                    .is_some_and(Vec::is_empty),
            "Packaged seeded rehearsal changed or charged imaginary materials"
        );
        println!(
            "Offline packaged Greatsword rehearsal including startup {:.2} ms",
            pack::millis(start)
        );
        Ok(())
    }
    fn db(&self) -> Result<String> {
        Ok(digest(fs::read(storage::database(&self.home))?))
    }
    fn drops(&self) -> Result<()> {
        fs::write(
            self.home.join("ring.txt"),
            include_str!("../fixtures/ring.txt"),
        )?;
        let loot = self.call(&[
            "quick-loot",
            "--league",
            "Practice",
            "--file",
            "ring.txt",
            "--record",
            "--offline",
        ])?;
        ensure!(loot["table"][0]["loot_id"] == 1, "Missing new loot ID");
        Ok(())
    }
    fn snapshot(&self) -> Result<String> {
        self.drops()?;
        self.import_character()
    }
    fn import_character(&self) -> Result<String> {
        fs::write(
            self.home.join("character.json"),
            include_str!("../fixtures/complete.json"),
        )?;
        let sync = [
            "character-sync",
            "Example",
            "--league",
            "Practice",
            "--fixture",
            "character.json",
        ];
        let result = self.call(&sync)?;
        ensure!(result["totals"]["skill"] == "Spark" && result["status"] == "updated");
        self.db()
    }
    fn proposal(&self, source: &str, kind: &str) -> Result<String> {
        let reply = self.call(&["updates", "check", "--source", source])?;
        ensure!(reply["proposal"]["kind"] == kind, "Unexpected proposal");
        Ok(reply["proposal"]["receipt"]
            .as_str()
            .context("Missing receipt")?
            .into())
    }
    fn other(&self) -> Result<(String, String)> {
        let path =
            PathBuf::from(env::var_os("POB2_TEST_ALTERNATE").context("Set POB2_TEST_ALTERNATE")?);
        let data = read_bounded(&path, pack::MAX_PACK)?;
        let candidate = pack::verify(&data, &pack::trust_anchor()?)?;
        ensure!(
            candidate.digest != self.source.files[0].sha256,
            "Choose a distinct calculator"
        );
        fs::write(self.home.join("alternate.pack"), data)?;
        Ok((candidate.revision.version, candidate.digest))
    }
}
fn copy_verified(folder: &Path, env_id: &str) -> Result<Manifest> {
    let source = PathBuf::from(env::var_os(env_id).context(env_id.to_owned())?);
    ensure!(
        fs::read_dir(&source)?.count() == FILES.len() + 1,
        "Unexpected package files"
    );
    let bytes = read_bounded(&source.join(INDEX), MAX_INDEX)?;
    let index = Manifest::decode(&bytes, &authority()?)?;
    ensure!(
        index.application.is_some(),
        "Expected an application release"
    );
    fs::create_dir(folder)?;
    for f in &index.files {
        let data = read_bounded(&source.join(&f.name), f.size)?;
        f.verify(&data)?;
        fs::write(folder.join(&f.name), data)?;
    }
    fs::write(folder.join(INDEX), bytes)?;
    Ok(index)
}

#[test]
#[ignore = "uses the verified extracted Windows package on a temporary desktop"]
fn native_window() -> Result<()> {
    let test = Install::clean()?;
    for _ in 0..2 {
        window::check(&test.exe(), &test.home, test.environment()?)?;
        ensure!(
            !storage::database(&test.home.join("PoB2-optimizer")).exists(),
            "Startup changed the database"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires an extracted signed release"]
fn offline_package() -> Result<()> {
    let test = Install::clean()?;
    let planner = test.pages(test.version())?;
    ensure!(!storage::database(&test.home).exists());
    let account = test.call(&["account-session"])?;
    ensure!(account["linked"] == false && account["scope"] == "account:characters");
    let start = Instant::now();
    test.drops()?;
    println!("First offline item {:.2} ms", pack::millis(start));
    let before = test.import_character()?;
    if planner {
        test.check_planner()?;
        ensure!(test.db()? == before, "Planner changed the saved database");
    }
    let gear = test.call(&[
        "gear-check",
        "Example",
        "--league",
        "Practice",
        "--loot-id",
        "1",
    ])?;
    let text = serde_json::to_string(&gear)?;
    ensure!(text.contains("Ring 1") && text.contains("Ring 2") && text.contains("Trial Band"));
    test.verify(test.version(), &test.source.engine.version)?;
    ensure!(test.db()? == before);
    fs::write(test.home.join("registration.json"), "null")?;
    ensure!(test.call(&["account-session"])?["available"] == false);
    fs::rename(test.folder.join(INDEX), test.folder.join("held.index"))?;
    test.reject(&["updates", "verify"])?;
    fs::rename(test.folder.join("held.index"), test.folder.join(INDEX))?;
    fs::rename(test.folder.join(BASELINE), test.folder.join("held.pack"))?;
    test.reject(&["updates", "verify"])?;
    if planner {
        let odds = test.call(&[
            "plan-craft",
            "--league",
            "Practice",
            "--example",
            "one-exalt",
            "--grade",
            "ordinary",
        ])?;
        ensure!(
            odds["odds"]["exalt"]["rows"][0]["mass"]["pool"] == 59675,
            "The embedded One Exalt catalog must work without the calculator"
        );
    }
    let replay = test.call(&[
        "quick-loot",
        "--league",
        "Practice",
        "--recent",
        "1",
        "--offline",
    ])?;
    ensure!(replay["table"][0]["loot_id"] == 1 && test.db()? == before);
    fs::rename(test.folder.join("held.pack"), test.folder.join(BASELINE))?;
    println!(
        "Offline desktop, character import, ring comparisons, disabled OAuth and engine-free replay passed"
    );
    Ok(())
}

#[test]
#[ignore = "requires an extracted release and a distinct compatible pack"]
fn engine_recovery() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let test = Install::clean()?;
    let before = test.snapshot()?;
    let host = digest(fs::read(test.exe())?);
    let (version, hash) = test.other()?;
    let name = "alternate.pack";
    let receipt = test.proposal(name, "engine")?;
    let apply = [
        "updates",
        "install",
        "--source",
        name,
        "--expected",
        &receipt,
    ];
    test.reject(&[
        "updates",
        "install",
        "--source",
        name,
        "--expected",
        &"0".repeat(64),
    ])?;
    let candidate = test.home.join(name);
    let valid = fs::read(&candidate)?;
    // A genuine standalone signature doesn't authorize replacing the inventory's baseline.
    let baseline = test.folder.join(BASELINE);
    let bundled = fs::read(&baseline)?;
    fs::write(&baseline, &valid)?;
    let invalid = test.call(&["updates", "status"])?;
    ensure!(
        invalid["active"].is_null(),
        "A different signed pack was accepted as the bundle"
    );
    test.reject(&["engine", "verify-bundle"])?;
    test.reject(&["engine", "recover"])?;
    test.reject(&["engine", "test"])?;
    ensure!(test.db()? == before);
    fs::write(&baseline, bundled)?;
    let mut broken = valid.clone();
    *broken.last_mut().unwrap() ^= 1;
    fs::write(&candidate, &broken)?;
    test.reject(&apply)?;
    ensure!(test.call(&["engine", "status"])?["active"] == "baseline");
    fs::write(&candidate, &valid)?;
    let changed = test.call(&apply)?;
    ensure!(changed["restart"] == false && changed["calculator"]["selected"]["active"] == hash);
    println!(
        "Calculator switch including validation {} ms",
        changed["elapsed_ms"]
    );
    test.reject(&apply)?;
    test.verify(test.version(), &version)?;
    let dir = test.home.join("engines");
    let file = dir.join("selection.json");
    let marker = fs::read(&file)?;
    let lock = fs::File::options().read(true).share_mode(1).open(&file)?;
    test.reject(&["engine", "rollback"])?;
    ensure!(
        fs::read(&file)? == marker,
        "Interrupted commit changed the active pack"
    );
    drop(lock);
    let start = Instant::now();
    let rolled = test.call(&["engine", "rollback"])?;
    ensure!(rolled["selected"]["active"] == "baseline" && rolled["selected"]["previous"] == hash);
    println!(
        "Calculator rollback including validation {:.1} ms",
        pack::millis(start)
    );
    test.verify(test.version(), &test.source.engine.version)?;
    // The old proposal was for a different previous selection.
    test.reject(&apply)?;
    let reviewed = test.call(&["engine", "check", "--source", name])?;
    let revision = reviewed["proposal"]["engine"].clone();
    let expected = reviewed["proposal"]["receipt"]
        .as_str()
        .context("Missing engine receipt")?;
    test.reject(&["engine", "update", "--source", name, "--expected", &receipt])?;
    let commit = revision["source"].as_str().context("Missing commit")?;
    test.reject(&[
        "engine",
        "update",
        "--source",
        name,
        "--version",
        &version,
        "--commit",
        &"f".repeat(40),
    ])?;
    test.call(&[
        "engine",
        "update",
        "--source",
        name,
        "--version",
        &version,
        "--commit",
        commit,
        "--expected",
        expected,
    ])?;
    fs::write(dir.join(format!("{hash}.pack")), broken)?;
    test.reject(&["updates", "verify"])?;
    let info = test.call(&["updates", "status"])?;
    ensure!(
        info["active"].is_null()
            && info["previous"]["revision"]["version"] == test.source.engine.version
    );
    test.call(&["engine", "rollback"])?;
    fs::write(&file, b"{")?;
    test.reject(&["engine", "status"])?;
    test.call(&["engine", "recover"])?;
    test.verify(test.version(), &test.source.engine.version)?;
    ensure!(host == digest(fs::read(test.exe())?) && test.db()? == before);
    println!(
        "Changed inputs, interrupted activation, altered pack and unreadable selector recovered with identical EXE and DB"
    );
    Ok(())
}

#[test]
#[ignore = "requires a newer signed local application and alternate calculator"]
fn application_pair() -> Result<()> {
    let test = Install::clean()?;
    let before = test.snapshot()?;
    let (previous_engine, previous_id) = test.other()?;
    test.call(&["engine", "install", "--source", "alternate.pack"])?;
    let next = test.home.join("next");
    let candidate = copy_verified(&next, "POB2_TEST_CANDIDATE")?;
    let version = candidate.application.as_deref().unwrap();
    let receipt = test.proposal("next", "application")?;
    let apply = [
        "updates",
        "install",
        "--source",
        "next",
        "--expected",
        &receipt,
    ];
    let index = next.join(INDEX);
    let good = fs::read(&index)?;
    let id = digest(&good);
    fs::write(&index, b"invalid")?;
    test.reject(&apply)?;
    fs::write(&index, good)?;
    let exe = next.join(PROGRAM);
    let bytes = fs::read(&exe)?;
    fs::write(&exe, b"changed")?;
    test.reject(&apply)?;
    ensure!(test.call(&["desktop-info"])?["version"] == test.version());
    fs::write(&exe, bytes)?;
    let slots = test.home.join("engines");
    let running = slots.join("selection.json");
    let running_lock = fs::File::options()
        .read(true)
        .write(true)
        .open(slots.join("update.lock"))?;
    fs2::FileExt::try_lock_exclusive(&running_lock)?;
    test.reject(&apply)?;
    drop(running_lock);
    let changed = test.call(&apply)?;
    ensure!(changed["restart"] == true);
    println!(
        "Native upgrade including validation {} ms",
        changed["elapsed_ms"]
    );
    let status = test.call(&["updates", "status"])?;
    ensure!(status["application"] == version && status["previous_application"]["id"] == "original");
    if test.pages(version)? {
        let sword = test.call(&["plan-craft", "--league", "Practice", "--example", "sword73"])?;
        ensure!(
            sword["conflicts"].as_array().is_some_and(|c| c.len() == 5)
                && sword["eligibility"].as_array().is_some_and(|e| e
                    .iter()
                    .filter(|v| v["allowed"] == true)
                    .count()
                    == 1)
                && test.db()? == before,
            "Upgraded planner failed item level validation or changed data"
        );
    }
    let first = test.folder.to_str().context("Test folder")?;
    test.reject(&["updates", "check", "--source", first])?;
    test.reject(&["updates", "restore", "--expected", "wrong"])?;
    test.verify(version, &candidate.engine.version)?;
    // Simulate an independent update of the newer host before returning to the original.
    test.call(&["engine", "install", "--source", "alternate.pack"])?;
    let restored = test.call(&["updates", "restore", "--expected", "original"])?;
    ensure!(restored["restart"] == true);
    println!(
        "Native rollback including validation {} ms",
        restored["elapsed_ms"]
    );
    test.verify(test.version(), &previous_engine)?;
    let next_choice = test.call(&["updates", "check", "--source", "next"])?;
    ensure!(
        next_choice["proposal"]["engine"]["version"] == previous_engine,
        "An independent calculator in the next application was hidden from review"
    );
    let pin = next_choice["proposal"]["receipt"]
        .as_str()
        .context("Missing reinstall receipt")?;
    let reapply = ["updates", "install", "--source", "next", "--expected", pin];
    let standby = slots.join(&id).join("selection.json");
    let saved = fs::read(&standby)?;
    fs::write(&standby, br#"{"active":"baseline","previous":null}"#)?;
    test.reject(&reapply)?;
    fs::write(&standby, saved)?;
    test.call(&reapply)?;
    test.verify(version, &previous_engine)?;
    test.call(&["engine", "rollback"])?;
    // The original can be repaired even while its own selector is unreachable
    // through normal CLI commands forwarded to the running host.
    let valid_original = fs::read(&running)?;
    for damaged in [
        br#"{"#.to_vec(),
        serde_json::to_vec(&serde_json::json!({"active":"f".repeat(64),"previous":previous_id}))?,
    ] {
        fs::write(&running, damaged)?;
        test.reject(&["updates", "restore", "--expected", "original"])?;
        test.call(&["updates", "recover"])?;
        ensure!(test.call(&["engine", "status"])?["active"] == "baseline");
        test.verify(test.version(), &test.source.engine.version)?;
        ensure!(test.db()? == before);
        fs::write(&running, &valid_original)?;
        test.call(&["updates", "restore", "--expected", &id])?;
    }
    let versions = test.folder.join(".versions");
    let selected = versions.join(&id);
    let installed = selected.join(PROGRAM);
    fs::write(&installed, b"broken")?;
    let fallback = test.call(&["updates", "status"])?;
    ensure!(
        fallback["application"] == test.version(),
        "Did not return to the original"
    );
    ensure!(
        fallback["installed_application"].is_null()
            && fallback["warnings"]
                .as_array()
                .is_some_and(|v| !v.is_empty()),
        "Damaged application incorrectly identified as ready to launch"
    );
    test.reject(&["updates", "verify"])?;
    test.call(&["updates", "recover"])?;
    fs::write(versions.join("current.json"), b"{")?;
    let info = test.call(&["updates", "status"])?;
    ensure!(info["can_recover_program"] == true);
    test.call(&["updates", "recover"])?;
    test.verify(test.version(), &previous_engine)?;
    ensure!(test.db()? == before);
    let receipt = test.proposal("next", "application")?;
    test.call(&[
        "updates",
        "install",
        "--source",
        "next",
        "--expected",
        &receipt,
    ])?;
    test.verify(version, &candidate.engine.version)?;
    ensure!(test.db()? == before);
    println!(
        "Changed program, downgrade, fallback, damaged selection, restore and reinstall checked. Database unchanged"
    );
    Ok(())
}
