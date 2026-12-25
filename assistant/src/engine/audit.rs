//! Repeatable offline end-to-end validation for the exact executable under test.
use super::{DEMO, update::Installation, worker::Worker};
use crate::pack::{MAX_PACK, digest, millis, read_bounded};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

fn timed(mut worker: Worker) -> Result<Value> {
    let mut warm = Vec::new();
    let result = worker.validate()?;
    for _ in 0..7 {
        let now = Instant::now();
        worker.control()?;
        warm.push(millis(now));
    }
    warm.sort_by(f64::total_cmp);
    Ok(json!({"info":worker.info,"validation":result,"warm_three_ms":warm[3]}))
}

pub fn audit(first: &Path, second: &Path, broken: &Path) -> Result<Value> {
    let exe = std::env::current_exe()?;
    let host = digest(fs::read(&exe)?);
    let temp = tempfile::Builder::new().prefix("PoE2 test Ω ").tempdir()?;
    let app = Installation {
        baseline: first.to_path_buf(),
        directory: temp.path().join("engines"),
    };
    let saved = temp.path().join("practice.xml");
    fs::write(&saved, DEMO)?;
    let before = timed(app.open()?)?;
    exercise_failed_inputs(app.open()?)?;
    let mut running = app.open()?;
    let running_revision = running.info.revision.source.clone();
    let stopped = Arc::new(AtomicBool::new(false));
    let finished = stopped.clone();
    let (ready, receive) = std::sync::mpsc::channel();
    let in_flight = thread::spawn(move || -> Result<usize> {
        let mut jobs = 0;
        ready.send(())?;
        while !finished.load(Ordering::Acquire) && jobs < 200 {
            running.control()?;
            jobs += 1;
        }
        running.control()?;
        Ok(jobs)
    });
    receive.recv()?;
    let installed = app.install(second, None);
    stopped.store(true, Ordering::Release);
    let jobs = in_flight
        .join()
        .map_err(|_| anyhow::anyhow!("Interrupted active worker"))??;
    let installed = installed?;
    ensure!(
        jobs > 0 && installed.revision.source != running_revision,
        "Expected two revisions"
    );
    let after = timed(app.open()?)?;
    let selection = app.selection()?;
    let mut errors = Vec::new();
    let bad = temp.path().join("invalid.pack");
    let original = read_bounded(second, MAX_PACK)?;
    for kind in ["malformed", "signature", "payload", "bridge"] {
        let path = if kind == "bridge" {
            broken
        } else {
            let mut bytes = original.clone();
            match kind {
                "malformed" => bytes.truncate(62),
                "signature" => bytes[16] ^= 1,
                _ => *bytes.last_mut().unwrap() ^= 1,
            }
            fs::write(&bad, bytes)?;
            &bad
        };
        let Err(error) = app.install(path, None) else {
            anyhow::bail!("Accepted invalid {kind}")
        };
        ensure!(
            app.selection()? == selection && fs::read_to_string(&saved)? == DEMO,
            "Rejected pack changed active data"
        );
        errors.push(json!({"test":kind,"rejected":error.to_string()}));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Force the actual post-validation atomic replace to fail.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(app.directory.join("selection.json"))?;
        let error = app
            .rollback()
            .err()
            .context("Replaced a locked selection")?;
        ensure!(
            error.chain().any(|e| e.is::<tempfile::PersistError>()),
            "Expected a blocked write, got {error}"
        );
        drop(held);
    }
    let restarted = app.open()?;
    ensure!(
        restarted.info.revision == installed.revision && app.selection()? == selection,
        "Restart lost selection"
    );
    timed(restarted)?;
    let restored = app.rollback()?;
    let mut cold = app.open()?;
    ensure!(
        cold.info.revision.source == running_revision && fs::read_to_string(saved)? == DEMO,
        "Rollback changed saved data"
    );
    cold.control()?;
    ensure!(digest(fs::read(exe)?) == host, "Host binary changed");
    Ok(
        json!({"host_sha256":host,"before":before,"install":installed,"after":after,"old_batches":jobs,
        "rejections":errors,"restart":true,"saved_unchanged":true,"rollback":restored}),
    )
}

fn exercise_failed_inputs(mut worker: Worker) -> Result<()> {
    let before = worker.control()?;
    for (label, bad) in [
        (
            "unsupported",
            DEMO.replace("targetVersion=\"0_1\"", "targetVersion=\"0_0\""),
        ),
        ("malformed", DEMO.replace("</Tree>", "</Unknown>")),
    ] {
        ensure!(worker.calculate(vec![bad]).is_err(), "Accepted {label} XML");
        ensure!(
            worker.control()? == before,
            "Invalid XML affected the next request"
        );
    }
    let mut invalid: Value = serde_json::from_str(include_str!("../../fixtures/character.json"))?;
    invalid["equipment"][0]["baseType"] = json!("Nonexistent Ring");
    invalid["equipment"][0]["typeLine"] = json!("Nonexistent Ring");
    ensure!(
        worker.import(DEMO, invalid).is_err(),
        "Silently dropped invalid equipment"
    );
    ensure!(
        worker.control()? == before,
        "Invalid import affected the next request"
    );
    Ok(())
}
