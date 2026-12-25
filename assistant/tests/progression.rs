use anyhow::Result;
use clap::Parser;
use pob2_optimizer::{
    cli::Cli,
    progression::{Choices, Request},
    storage,
};
use serde_json::{Value, json};
use std::path::Path;
#[path = "common/progression.rs"]
mod fixtures;

fn command(h: &Path, options: &[&str]) -> Result<Value> {
    let file = h.join("options.json");
    std::fs::write(&file, fixtures::CHOICES)?;
    let c = Cli::try_parse_from(
        [
            "optimizer",
            "--home",
            h.to_str().unwrap(),
            "progress",
            "Sample",
            "--league",
            fixtures::L,
            "--estimates",
            "--options",
            file.to_str().unwrap(),
            "--to-level",
            "75",
        ]
        .into_iter()
        .chain(options.iter().copied()),
    )?;
    Ok(serde_json::from_str(&c.execute()?)?)
}
#[test]
fn offline_is_ordered_conditional_and_does_not_spend() -> Result<()> {
    let t = tempfile::tempdir()?;
    let h = t.path();
    fixtures::setup(h)?;
    let saved = std::fs::read(storage::database(h))?;
    let result = command(h, &["--search", "maps"])?;
    assert_eq!(result["mode"], "estimates");
    assert_eq!(result["points"]["earned"], 10);
    assert_eq!(result["budget"]["spent"], 0);
    assert_eq!(result["budget"]["spendable"]["ex"], "5");
    assert_eq!(result["actions"], json!([]));
    let rows = result["suggestions"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(
        rows.iter()
            .all(|r| r["confidence"] == "unverified" && r["reason"].is_string())
    );
    assert_eq!(rows.last().unwrap()["at_level"], 70);
    assert_eq!(rows.last().unwrap()["expected_gains"]["life"], 66.);
    let link = rows.last().unwrap()["trade_link"]["url"].as_str().unwrap();
    assert!(pob2_optimizer::trade::buyout(link, fixtures::L).is_ok());
    let path = rows.iter().find(|r| r["kind"] == "passive").unwrap();
    assert!(path["cost"]["points"].is_null());
    assert_eq!(saved, std::fs::read(storage::database(h))?);
    Ok(())
}
#[test]
fn tightening_a_reserve_excludes_unaffordable_steps_without_overriding_saved_terms() -> Result<()> {
    let t = tempfile::tempdir()?;
    let h = t.path();
    fixtures::setup(h)?;
    let result = command(
        h,
        &[
            "--search",
            "maps",
            "--reserve",
            "ex=7",
            "--cap",
            "99",
            "--support-sockets",
            "0",
        ],
    )?;
    assert_eq!(result["budget"]["cap"], "5");
    assert_eq!(result["budget"]["spendable"]["ex"], "1");
    assert_eq!(result["excluded"].as_array().unwrap().len(), 3);
    assert_eq!(result["actions"], json!([]));
    let fresh = command(h, &["--search", "maps", "--reserve", "ex=1"])?;
    assert_eq!(fresh["budget"]["spendable"]["ex"], "5");
    assert_eq!(
        command(h, &[])?["budget"]["missing_balances"],
        json!(["ex"])
    );
    Ok(())
}
#[test]
fn rejects_empty_or_conflicting_input_and_impossible_bounds() -> Result<()> {
    for value in [
        json!({"gems":[{"level":3,"owned":true,"price":{"ex":2}}]}),
        json!({"supports":[{"name":"a"},{"name":"A"}]}),
        json!({"passives":[{"id":0}]}),
        json!({"passives":[{"id":1,"attribute":"armour"}]}),
        json!({"gems":[{"level":3,"price":{"ex":0}}]}),
        json!({"gems":[{"level":21}]}),
        json!({"gems":[{"level":3,"price":{"ex":1,"chaos":2}}]}),
        json!({"supports":[{"name":"a","path":"x"}]}),
        json!({"choices":[]}),
    ] {
        assert!(
            serde_json::from_value::<Choices>(value.clone())
                .map_or(true, |v| v.validate().is_err()),
            "accepted {value}"
        );
    }
    let h = tempfile::tempdir()?;
    let (db, s, plan, mut options) = fixtures::setup(h.path())?;
    for (target, sockets, unspent, actions) in [
        (65, 2, 0, 6),
        (101, 1, 1, 6),
        (70, 6, 0, 6),
        (75, 1, 65, 6),
        (75, 1, 2, 0),
    ] {
        options.target = target;
        options.sockets = Some(sockets);
        options.unspent = unspent;
        options.actions = actions;
        assert!(
            Request {
                db: &db,
                s: &s,
                plan: &plan,
                options: &options,
                at: storage::now()
            }
            .run(None)
            .is_err()
        );
    }
    Ok(())
}
