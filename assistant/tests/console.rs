//! Exercise the public Windows entry point across processes. All reads and
//! writes use a synthetic temporary home and explicit files. No live providers.
use anyhow::{Context, Result, ensure};
use pob2_optimizer::{storage, trade};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

struct Case(tempfile::TempDir);
impl Case {
    fn new() -> Result<Self> {
        Ok(Self(tempfile::tempdir()?))
    }
    fn home(&self) -> &Path {
        self.0.path()
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(fs::read(storage::database(self.home()))?)
    }
    fn call(&self, args: &[&str]) -> Result<Value> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_poe2-optimizer"));
        cmd.current_dir(env!("CARGO_MANIFEST_DIR"))
            .arg("--home")
            .arg(self.home())
            .args(args)
            .args(["--league", "Practice"]);
        #[cfg(windows)]
        cmd.env(
            "PATH",
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32"),
        );
        let output = cmd.output()?;
        ensure!(
            output.status.success(),
            "{args:?} failed. {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout)
            .with_context(|| format!("Invalid JSON from {args:?}"))
    }
}
const GLOVE: &str = "fixtures/progression-gloves.txt";
const BOOTS: &str = "fixtures/progression-boots.txt";
const RING: &str = "fixtures/ring.txt";
const SAMPLE: &str = "Sample";
#[test]
fn files_to_owned_gear_saved_plan_payment_and_reconciliation() -> Result<()> {
    let t = Case::new()?;
    t.call(&["start", "Notes"])?;
    t.call(&[
        "sync",
        SAMPLE,
        "fixtures/demo.pobxml",
        "--estimates",
        "--new-only",
    ])?;
    t.call(&["level", SAMPLE, "65"])?;
    let settings = t.home().join("settings.json");
    fs::write(
        &settings,
        json!({"baseline":{"life":800,"speed":15,"fire":50},"weights":{"life":0.2}}).to_string(),
    )?;
    t.call(&["profile", SAMPLE, "--file", settings.to_str().unwrap()])?;
    assert_eq!(t.call(&["show", SAMPLE])?["manual_level"]["level"], 65);
    let balances = t.call(&["currency", "--set", "ex=8", "div=2"])?["balances"].clone();
    assert_eq!(balances["ex"], 8);
    let pending = t.call(&["stash", "import", "--tab", "Rings", "--file", RING])?;
    assert_eq!(pending["batch"], 1);
    let review = t.call(&["stash", "review", "--batch", "1", "--raw"])?;
    assert_eq!(review["pending"][0]["name"], "Trial Band");
    t.call(&["stash", "accept", "--batch", "1", "--only", "1"])?;
    t.call(&["stash", "list", "--query", "Band", "--scores"])?;
    let owned = t.call(&[
        "owned",
        SAMPLE,
        "--slots",
        "Ring 1",
        "Ring 2",
        "--estimates",
    ])?;
    assert_eq!(owned["coverage"]["complete"], true);
    let draft = [
        "trade-plan",
        SAMPLE,
        "maps",
        "--slots",
        "Boots",
        "Gloves",
        "--future-level",
        "75",
        "--reserve",
        "ex=3",
        "--cap",
        "5",
        "--estimates",
    ];
    let unchanged = t.bytes()?;
    let preview = t.call(&[draft.as_slice(), &["--preview"]].concat())?;
    assert_eq!(preview["saved"], false);
    assert_eq!(t.bytes()?, unchanged);
    let made = t.call(&draft)?;
    assert_eq!(made["saved"], true);
    trade::buyout(
        made["trade_url"].as_str().context("missing draft link")?,
        "Practice",
    )?;
    let offer = t.call(&[
        "offer",
        SAMPLE,
        "maps",
        "guard",
        "--file",
        GLOVE,
        "--currency",
        "ex",
        "--price",
        "3",
        "--slots",
        "Gloves",
    ])?;
    assert_eq!(offer["listing_id"], "guard");
    let edit = t.call(&[
        "offer",
        SAMPLE,
        "maps",
        "guard",
        "--update",
        "--price",
        "2",
        "--currency",
        "ex",
    ])?;
    assert_eq!(edit["ask_history"].as_array().unwrap().len(), 1);
    let future = t.call(&[
        "offer",
        SAMPLE,
        "maps",
        "step",
        "--file",
        BOOTS,
        "--currency",
        "ex",
        "--price",
        "3",
        "--slots",
        "Boots",
    ])?;
    assert_eq!(future["required_level"], 70);
    let snapshot = t.bytes()?;
    t.call(&["search", SAMPLE, "maps", "--queue"])?;
    t.call(&["search", SAMPLE, "maps", "--links", "guard", "step"])?;
    t.call(&["search", SAMPLE, "maps", "--fresh-market"])?;
    for command in ["rank", "loadout", "optimize"] {
        let report = t.call(&[command, SAMPLE, "maps", "--estimates", "--exhaustive"])?;
        assert!(report["coverage"]["complete"].is_boolean());
        assert_eq!(report["spendable"]["ex"], "5");
    }
    t.call(&[
        "analyze",
        SAMPLE,
        "--slots",
        "Gloves",
        "Boots",
        "--estimates",
    ])?;
    t.call(&[
        "craft",
        SAMPLE,
        "fixtures/craft-boots.txt",
        "--slot",
        "Boots",
        "--search",
        "maps",
        "--estimates",
    ])?;
    let plan = t.call(&[
        "progress",
        SAMPLE,
        "--search",
        "maps",
        "--to-level",
        "75",
        "--support-sockets",
        "2",
        "--options",
        "fixtures/progression.json",
        "--estimates",
    ])?;
    assert_eq!(plan["mode"], "estimates");
    assert_eq!(t.bytes()?, snapshot);
    t.call(&["offer", SAMPLE, "maps", "step", "--withdraw"])?;
    t.call(&[
        "purchase", SAMPLE, "maps", "guard", "--paid", "ex=1", "--equip", "Gloves",
    ])?;
    let list = t.call(&["purchases", SAMPLE])?;
    assert_eq!(list["items"][0]["status"], "equipped");
    assert_eq!(list["items"][0]["ask"]["ex"], "2");
    assert_eq!(list["total_paid"]["ex"], "1");
    assert_eq!(t.call(&["currency", "--history"])?["balances"], balances);
    t.call(&["equip", SAMPLE, "Gloves", "--use-import"])?;
    t.call(&["purchases", SAMPLE, "--unavailable", "1"])?;
    t.call(&["purchases", SAMPLE, "--available", "1"])?;
    t.call(&["equip", SAMPLE, "Gloves", "--purchase-id", "1"])?;
    t.call(&["history", SAMPLE])?;
    t.call(&["stash", "remove", "--id", "1"])?;
    t.call(&["stash", "import", "--tab", "Rings", "--file", RING])?;
    assert_eq!(
        t.call(&["stash", "discard", "--batch", "2"])?["discarded"],
        2
    );
    Ok(())
}
#[test]
fn loot_equipping_and_socket_reports_are_explicit() -> Result<()> {
    let t = Case::new()?;
    t.call(&["sync", SAMPLE, "fixtures/demo.pobxml", "--estimates"])?;
    let before = t.bytes()?;
    let loot = ["loot", SAMPLE, "--file", RING, "--offline", "--estimates"];
    let private = t.call(&[loot.as_slice(), &["--private"]].concat())?;
    assert_eq!(private["cache_requested"], false);
    assert_eq!(before, t.bytes()?);
    t.call(&[loot.as_slice(), &["--record"]].concat())?;
    t.call(&["equip", SAMPLE, "Ring 2", "--loot-id", "1"])?;
    let rune = [
        "rune",
        SAMPLE,
        "Boots",
        "--name",
        "Desert Rune",
        "--add-socket",
    ];
    let unchanged = t.bytes()?;
    assert!(t.call(&rune).unwrap_err().to_string().contains("level 15"));
    assert_eq!(unchanged, t.bytes()?);
    t.call(&["level", SAMPLE, "65"])?;
    t.call(&rune)?;
    let show = t.call(&["show", SAMPLE])?;
    assert_eq!(show["socketed"]["Boots"][0], "Desert Rune");
    assert_eq!(show["reported_slots"]["Ring 2"]["source"], "loot");
    assert!(
        t.call(&["equip", "Different", "Ring 2", "--loot-id", "1"])
            .is_err()
    );
    Ok(())
}

#[test]
fn explicit_export_inventory_and_bookmark_are_local_only() -> Result<()> {
    use std::{io::Write, process::Stdio};
    let t = Case::new()?;
    let root = t.home().join("imports/first");
    fs::create_dir_all(&root)?;
    let path = root.join("sample.XML");
    fs::write(&path, pob2_optimizer::engine::DEMO)?;
    fs::write(root.join("settings.json"), "never read")?;
    let listed = Command::new(env!("CARGO_BIN_EXE_poe2-optimizer"))
        .arg("--home")
        .arg(t.home())
        .args(["builds", "--folder"])
        .arg(&root)
        .output()?;
    assert!(listed.status.success());
    assert_eq!(
        serde_json::from_slice::<Vec<std::path::PathBuf>>(&listed.stdout)?,
        vec![path]
    );
    t.call(&["sync", SAMPLE, "--estimates"])?;
    fs::write(t.home().join("imports/Sample.xml"), "invalid")?;
    assert!(t.call(&["sync", SAMPLE, "--estimates"]).is_err());
    let send = |text: &str| -> Result<bool> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_poe2-optimizer"))
            .arg("--home")
            .arg(t.home())
            .args(["character-page", SAMPLE, "--stdin", "--league", "Practice"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child.stdin.take().unwrap().write_all(text.as_bytes())?;
        let out = child.wait_with_output()?;
        assert!(!String::from_utf8_lossy(&out.stderr).contains("SENTINEL"));
        Ok(out.status.success())
    };
    let url = "https://poe.ninja/poe2/profile/fictional/Practice/character/Sample";
    assert!(send(url)?);
    for other in [
        url.replace("Practice", "Other"),
        url.replace("Sample", "Other"),
        url.replace("fictional", "%2F"),
        format!("{url}?token=SENTINEL"),
        url.replace("poe.ninja", "example.org"),
    ] {
        assert!(!send(&other)?);
    }
    assert_eq!(t.call(&["show", SAMPLE, "--raw"])?["character_page"], url);
    assert_eq!(
        t.call(&["character-page", SAMPLE, "--clear"])?["saved"],
        false
    );
    assert!(t.call(&["show", SAMPLE, "--raw"])?["character_page"].is_null());
    Ok(())
}
