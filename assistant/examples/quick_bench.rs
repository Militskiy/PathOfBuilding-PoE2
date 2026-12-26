//! Run from the repository root after a release build. Use a disposable home and no external programs.
use anyhow::{Context, Result, ensure};
use clap::Parser;
use pob2_optimizer::{
    cli::Cli,
    item::Item,
    price::{self, Observation},
    storage,
    trade::filters,
};
use serde_json::json;
use std::{fs, path::Path, process::Command, time::Instant};

fn summary(mut values: Vec<f64>) -> serde_json::Value {
    values.sort_by(f64::total_cmp);
    let len = values.len();
    json!({"runs":len,"median_ms":(values[(len-1)/2]+values[len/2])/2.,"p95_ms":values[(len*95).div_ceil(100)-1]})
}
fn seed(home: &Path, items: &[String]) -> Result<()> {
    let db = storage::open(home, true)?;
    let now = storage::now();
    for (i, text) in items.iter().enumerate() {
        let s = filters::loot("Practice", &Item::parse(text)?, true)?.context("missing search")?;
        let values: &[u32] = match i {
            0 => &[10, 10, 11, 11],
            1 => &[4, 5, 5, 9],
            _ => &[1, 1, 1],
        };
        let o = Observation {
            league: "Practice".into(),
            key: s.key,
            url: s.url,
            broader: false,
            observed_at: storage::timestamp(now),
            matches: Some(values.len() as u32),
            asks: values.iter().map(|n| format!("ex={n}")).collect(),
            gold_fee: None,
        };
        price::record(&db, &o, now)?;
    }
    Ok(())
}
fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let file = home.join("eight.json");
    let source = include_str!("../fixtures/eight.json");
    let items: Vec<String> = serde_json::from_str(source)?;
    fs::write(&file, source)?;
    seed(home, &items)?;
    let base = home.join("seed.sqlite3");
    let dest = storage::database(home);
    fs::copy(&dest, &base)?;
    let exe = home.join("poe2-optimizer.exe");
    let built = std::env::current_exe()?
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("poe2-optimizer.exe");
    fs::copy(
        std::env::args_os().nth(1).map(Into::into).unwrap_or(built),
        &exe,
    )?;
    ensure!(
        !home.join("baseline.pack").exists(),
        "Engine must be absent"
    );
    let args = [
        "poe2-optimizer",
        "--home",
        home.to_str().unwrap(),
        "quick-loot",
        "--league",
        "Practice",
        "--file",
        file.to_str().unwrap(),
        "--record",
        "--offline",
        "--table",
    ];
    let mut cold = vec![];
    let mut warm = vec![];
    for _ in 0..25 {
        for process in [true, false] {
            fs::copy(&base, &dest)?;
            let start = Instant::now();
            let text = if process {
                let mut cmd = Command::new(&exe);
                let mut cmd = cmd
                    .args(&args[1..])
                    .current_dir(home)
                    .env("PATH", r"C:\Windows\System32")
                    .env("LOCALAPPDATA", home);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd = cmd.creation_flags(0x08000000);
                }
                let output = cmd.output()?;
                ensure!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                String::from_utf8(output.stdout)?
            } else {
                Cli::try_parse_from(args)?.execute()?
            };
            let time = start.elapsed().as_secs_f64() * 1000.;
            ensure!(
                text.contains("10.5 Ex")
                    && text.matches("https://").count() >= 8
                    && text.contains("8 saved")
                    && text.contains("Standout"),
                "Incomplete result"
            );
            if process {
                cold.push(time)
            } else {
                warm.push(time)
            }
        }
    }
    println!(
        "{}",
        json!({"cold":summary(cold),"warm":summary(warm),"mode":"record offline table","pack":false})
    );
    Ok(())
}
