use clap::{CommandFactory, Parser};
use pob2_optimizer::{
    cli::Cli,
    report::{Cell, Column, Row, Selection, Table},
};
use serde_json::{Value, json};
use std::fs;
const EIGHT: &str = include_str!("../fixtures/eight.json");
#[test]
fn shortcut_uses_supplied_input_and_private_never_publishes() {
    Cli::command().debug_assert();
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("Demo home");
    let file = tmp.path().join("test.json");
    let blades: Vec<String> = serde_json::from_str(EIGHT).unwrap();
    let stack = "Item Class: Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 17/20";
    fs::write(&file, json!([stack, blades[0], blades[1]]).to_string()).unwrap();
    let invoke = |extra: &[&str]| {
        let mut args = vec![
            "poe2-optimizer",
            "--home",
            home.to_str().unwrap(),
            "ql",
            "--league",
            "Practice",
            "--file",
            file.to_str().unwrap(),
            "--offline",
        ];
        args.extend(extra);
        Cli::try_parse_from(args).unwrap().execute().unwrap()
    };
    let private = invoke(&["--private"]);
    assert_eq!(private.matches("https://").count(), 2);
    assert!(!home.exists());
    let ro = invoke(&["--read-only", "--chat"]);
    assert_eq!(ro.matches("https://").count(), 2);
    assert!(!home.exists());
    let packet: Value = serde_json::from_str(&invoke(&["--desktop", "--read-only"])).unwrap();
    assert_eq!(packet["can_save"], false);
    assert_eq!(packet["row_ids"], json!([null, null, null]));
    assert_eq!(packet["searches"], json!([]));
    let brief = invoke(&[]);
    assert!(
        brief.contains("x17")
            && brief.contains("unknown")
            && brief.contains("0/100")
            && brief.contains(".md)")
    );
    let reports = fs::read_dir(home.join("v1/reports"))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(reports.len(), 1);
    let text = fs::read_to_string(reports[0].path()).unwrap();
    assert!(!text.contains("x17") && text.matches("https://").count() == 2);
    let all = invoke(&["--table", "--no-prices"]);
    assert!(!all.contains("https://") && all.contains("prices off"));
}
#[test]
fn filter_resets_page_unknowns_last_before_rounding() {
    let table = Table {
        columns: vec![Column::number("Price (Ex)", 100.)],
        rows: [Some(3.00001), None, Some(3.00002)]
            .into_iter()
            .enumerate()
            .map(|(i, n)| Row {
                id: i.to_string(),
                cells: vec![Cell::amount(n, "3", "ex")],
                extra_filter: if i == 0 {
                    "Target".into()
                } else {
                    "Other".into()
                },
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let mut s = Selection::default();
    s.ids.insert("0".into());
    s.sort_by(0, true);
    let order = s.order(&table);
    assert_eq!(order, vec![2, 0, 1]);
    assert_eq!(s.visible(&order, 1), [2]);
    s.sort_by(0, true);
    assert_eq!(s.order(&table), vec![0, 2, 1]);
    s.page = 2;
    s.filter("target".into());
    assert_eq!(s.page, 0);
    assert_eq!(s.order(&table), vec![0]);
    assert!(s.ids.contains("0"));
}
