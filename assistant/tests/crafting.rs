use anyhow::Result;
use clap::Parser;
use pob2_optimizer::{
    catalog,
    cli::Cli,
    craft::{Essence, Options, Request},
    storage,
};
use serde_json::{Value, json};
use std::path::Path;
#[path = "common/craft.rs"]
mod fixtures;
use fixtures::{BOOTS, MAGIC, setup};

fn cmd(h: &Path, txt: &str, args: &[&str]) -> Result<Value> {
    let file = h.join("copy.txt");
    std::fs::write(&file, txt)?;
    let c = Cli::try_parse_from(
        [
            "optimizer",
            "--home",
            h.to_str().unwrap(),
            "craft",
            "Sample",
            file.to_str().unwrap(),
            "--estimates",
            "--league",
            "Practice",
        ]
        .into_iter()
        .chain(args.iter().copied()),
    )?;
    Ok(serde_json::from_str(&c.execute()?)?)
}
#[test]
fn no_socket_credit_no_occupied_groups_and_no_implicit_spending() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let h = temp.path();
    setup(h)?;
    let before = std::fs::read(storage::database(h))?;
    let result = cmd(h, BOOTS, &["--reserve", "4"])?;
    assert_eq!(result["decision"], "hold");
    assert_eq!(result["crafting"]["open"], json!({"prefix":0,"suffix":1}));
    assert_eq!(result["outcomes"].as_array().unwrap().len(), 1);
    let lightning = &result["outcomes"][0];
    assert_eq!(lightning["family"], "Lightning");
    assert_eq!(lightning["low"]["additional_delta"]["lightning"], 10.);
    assert_eq!(lightning["high"]["additional_delta"]["lightning"], 20.);
    assert_eq!(result["budget"]["available"], "0");
    assert!(result["odds"]["probability"].is_null());
    assert_eq!(
        cmd(
            h,
            BOOTS,
            &["--unit", "chaos", "--attempt", "2", "--replacement", "1.5"]
        )?["decision"],
        "compare_replacement"
    );
    assert!(cmd(h, BOOTS, &["--unit", "chaos"]).is_err());
    assert!(cmd(h, BOOTS, &["--slot", "Ring 2"]).is_err());
    assert!(cmd(h, BOOTS, &["--attempt", "0"]).is_err());
    assert_eq!(before, std::fs::read(storage::database(h))?);
    Ok(())
}
#[test]
fn full_and_restricted_stop_ambiguous_holds_and_hybrid_counts_once() -> Result<()> {
    let h = tempfile::tempdir()?;
    let h = h.path();
    setup(h)?;
    let full = format!("{BOOTS}\n{{ Suffix Modifier }}\n+20% to Lightning Resistance");
    let report = cmd(h, &full, &["--replacement", "1"])?;
    assert_eq!(report["crafting"]["status"], "full");
    assert_eq!(report["decision"], "stop");
    assert_eq!(report["outcomes"], json!([]));
    assert!(report["control"]["fit"].is_object());
    assert_eq!(
        cmd(h, &format!("{BOOTS}\nCorrupted"), &[])?["decision"],
        "stop"
    );
    let unknown = cmd(
        h,
        &BOOTS.replace("+24 to Armour", "Immune to Freezing"),
        &[],
    )?;
    assert_eq!(unknown["crafting"]["status"], "unknown");
    let hybrid = cmd(
        h,
        &BOOTS.replace(
            "+24 to Armour",
            "+5 to maximum Energy Shield\n+3 to Evasion Rating",
        ),
        &[],
    )?;
    assert_eq!(hybrid["crafting"]["occupied"]["prefix"], 3);
    assert_eq!(hybrid["crafting"]["status"], "open");
    let low = cmd(h, &BOOTS.replace("Level: 40", "Level: 39"), &[])?;
    assert_eq!(low["outcomes"], json!([]));
    Ok(())
}
#[test]
fn promotion_requires_an_exact_catalog_and_omen_cannot_bypass_a_closed_side() -> Result<()> {
    let h = tempfile::tempdir()?;
    let h = h.path();
    setup(h)?;
    let aug = cmd(
        h,
        &MAGIC
            .split("{ Suffix")
            .next()
            .unwrap()
            .replace("Rough Greaves", "Simple Rough Greaves"),
        &["--base", "Rough Greaves"],
    )?;
    assert_eq!(aug["budget"]["code"], "aug");
    assert_eq!(aug["budget"]["balance"], 1);
    assert_eq!(cmd(h, MAGIC, &[])?["decision"], "stop");
    let v = cmd(h, MAGIC, &["--essence", "body"])?;
    assert_eq!(v["odds"]["guaranteed_modifier"], "IncreasedLife6");
    assert_eq!(v["crafting"]["result_rarity"], "Rare");
    assert_eq!(
        v["outcomes"][0]["high"]["additional_delta"],
        json!({"life":99.})
    );
    assert_eq!(
        cmd(h, &MAGIC.replace("Mana", "Life"), &["--essence", "body"])?["decision"],
        "stop"
    );
    let cat = rusqlite::Connection::open(catalog::path(h))?;
    cat.execute("UPDATE records SET data='{}' WHERE id='life'", [])?;
    assert_eq!(
        cmd(h, MAGIC, &["--essence", "body"])?["crafting"]["status"],
        "unknown"
    );
    assert_eq!(cmd(h, BOOTS, &["--omen", "prefix"])?["decision"], "stop");
    let v = cmd(
        h,
        BOOTS,
        &[
            "--omen",
            "suffix",
            "--omen-cost",
            "2",
            "--reserve-omen",
            "2",
        ],
    )?;
    assert_eq!(v["crafting"]["redundant"], true);
    assert_eq!(v["budget"]["omen"]["available"], "0");
    assert_eq!(v["attempt_in_budget_units"], "3");
    assert_eq!(v["decision"], "hold");
    Ok(())
}
#[test]
fn original_buyout_asks_stay_separate_from_owned_and_paid() -> Result<()> {
    let h = tempfile::tempdir()?;
    let h = h.path();
    setup(h)?;
    let file = h.join("plan.json");
    std::fs::write(&file,json!({"league":"Practice","slots":["Boots"],"budget":{"unit":"ex","reserve":{"ex":3},"cap":1,"convert":false},
        "listings":[{"id":"go","observed_at":storage::timestamp(storage::now()),"slots":["Boots"],"item":BOOTS.replace("Amber Step","Buy Step").replace("+30","+130"),"price":{"ex":1}},
            {"id":"unknown","slots":["Boots"],"item":BOOTS.replace("Amber Step","Undated Step").replace("+30","+140"),"price":{"ex":1}},
            {"id":"negative","slots":["Boots"],"item":"Item Class: Boots\nRarity: Rare\nFaint Step\nRough Greaves\nItem Level: 35\nImplicits: 0\n+1 to maximum Life","price":{"ex":1}},
            {"id":"over","slots":["Boots"],"item":BOOTS.replace("Amber Step","High Step").replace("+30","+150"),"price":{"ex":2}}]}).to_string())?;
    Cli::try_parse_from([
        "optimizer",
        "--home",
        h.to_str().unwrap(),
        "search",
        "Sample",
        "maps",
        "--league",
        "Practice",
        "--file",
        file.to_str().unwrap(),
    ])?
    .execute()?;
    let before = std::fs::read(storage::database(h))?;
    let report = cmd(h, BOOTS, &["--search", "maps", "--reserve", "1"])?;
    let undated = cmd(h, BOOTS, &["--search", "maps", "--offer", "unknown"])?;
    assert_eq!(undated["decision"], "hold");
    assert_eq!(undated["alternatives"]["buy"]["time_unknown"], true);
    assert_eq!(report["alternatives"]["buy"]["id"], "go");
    assert_eq!(
        report["alternatives"]["buy"]["availability_verified"],
        false
    );
    assert_eq!(report["budget"]["reserve"], "3");
    assert_eq!(report["decision"], "compare_replacement");
    assert!(report["replacement_search"]["excluded"]["over"].is_object());
    let search = &report["replacement_search"];
    assert_eq!(report["replacement_in_budget_units"], "1");
    assert!(undated["replacement_in_budget_units"].is_null());
    assert_eq!(search["shortfalls"][0]["id"], "over");
    assert!(search["excluded"]["negative"]["score"].as_f64().unwrap() <= 0.);
    assert_eq!(search["buy_coverage"]["attempted"], 3);
    assert_eq!(search["buy_coverage"]["qualifying"], 2);
    assert_eq!(search["buy_errors"], json!([]));
    for label in ["best_overall", "best_value", "cheapest"] {
        assert_eq!(search["recommendations"][label]["id"], "unknown");
    }
    assert_eq!(before, std::fs::read(storage::database(h))?);
    Ok(())
}
#[test]
fn actual_catalog_checks_body_against_the_fork() -> Result<()> {
    let Some(dir) = std::env::var_os("POB2_TEST_CATALOG_HOME") else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let h = temp.path();
    let (db, s) = setup(h)?;
    let index = catalog::require(Path::new(&dir))?;
    let options = Options {
        item: Some(h.join("magic.txt")),
        essence: Some(Essence::Body),
        ..Default::default()
    };
    let result = Request {
        db: &db,
        s: &s,
        catalog: Some(&index),
        options: &options,
        skill: None,
        at: 101,
    }
    .run(None)?;
    assert_eq!(
        result["odds"]["guaranteed_modifier"], "IncreasedLife6",
        "{}",
        result["crafting"]
    );
    Ok(())
}

#[test]
fn same_groups_and_conditional_rolls_across_item_loot_stash_and_craft() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let h = temp.path();
    let (db, _) = setup(h)?;
    storage::save(
        &db,
        "loot-rules",
        &json!({"boots":{"keep":32,"dump_below":32}}),
    )?;
    let path = h.join("boots.txt");
    let file = path.to_str().unwrap();
    let run = |args: &[&str]| -> Result<Value> {
        let parsed = Cli::try_parse_from(
            ["optimizer", "--home", h.to_str().unwrap()]
                .into_iter()
                .chain(args.iter().copied()),
        )?;
        Ok(serde_json::from_str(&parsed.execute()?)?)
    };
    let single = run(&["item", file, "--league", "Practice"])?;
    let study = &single["crafting"];
    assert_eq!(study["status"], "open");
    assert_eq!(study["promising"], true, "{study}");
    assert_eq!(study["targets"][0]["family"], "Lightning");
    assert_eq!(study["targets"][0]["side"], "suffix");
    assert_eq!(study["families_to_keep"], 1);
    assert_eq!(study["matches"], single["affixes"]);
    assert_eq!(single["salvage"]["sockets"], 1);
    assert_eq!(single["salvage"]["occupied"], true);
    assert!(single["salvage"]["yield"].is_null());
    let quick = run(&[
        "quick-loot",
        "--league",
        "Practice",
        "--file",
        file,
        "--offline",
    ])?;
    assert_eq!(quick["table"][0]["crafting"], *study);
    let character = run(&[
        "loot",
        "Sample",
        "--league",
        "Practice",
        "--file",
        file,
        "--offline",
        "--estimates",
    ])?;
    assert_eq!(character["table"][0]["crafting"]["open"], study["open"]);
    run(&[
        "stash", "import", "--league", "Practice", "--file", file, "--tab", "Gear",
    ])?;
    run(&["stash", "accept", "--league", "Practice", "--batch", "1"])?;
    let stash = run(&["stash", "list", "--league", "Practice", "--scores"])?;
    assert_eq!(stash["items"][0]["crafting"], *study);
    let a = cmd(h, BOOTS, &[])?;
    assert_eq!(a["crafting"]["open"], study["open"]);
    assert_eq!(a["blocked_groups"], study["blocked_groups"]);
    assert!(run(&["item", file, "--base", "Iron Ring"]).is_err());
    let bare = BOOTS
        .replace("Sockets: S\n", "")
        .replace("+12% to Lightning Resistance (rune)\n--------\n", "");
    std::fs::write(file, bare)?;
    let check = run(&[
        "quick-loot",
        "--league",
        "Practice",
        "--offline",
        "--file",
        file,
    ])?;
    assert_eq!(check["table"][0]["substats"]["band"], "dump");
    assert_eq!(check["table"][0]["action"], "review");
    assert!(
        check["table"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("affix"),
        "{}",
        check["table"][0]
    );
    Ok(())
}
