//! Repeatable offline planner timings. Run with cargo run --release --example craft_bench.
use anyhow::{Context, Result, ensure};
use pob2_optimizer::craft::planner::{
    Book, Cancel, Goals, Request, Resources, Status, analyze, example, read_item, replay,
};
use serde_json::{Value, json};
use std::time::Instant;

const N: usize = 51;
const LEAGUE: &str = "Practice";

fn sample(mut run: impl FnMut() -> Result<()>) -> Result<Value> {
    let mut measurements = Vec::with_capacity(N);
    for _ in 0..N {
        let start = Instant::now();
        run()?;
        measurements.push(start.elapsed().as_secs_f64() * 1000.);
    }
    measurements.sort_by(f64::total_cmp);
    Ok(json!({
        "runs":N, "median_ms":measurements[N/2],
        "p95_ms":measurements[(95*N).div_ceil(100)-1]
    }))
}

fn main() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let cancel = Cancel::default();
    let start = Instant::now();
    let boots = read_item(example("boots"))?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let req = Request {
        goals: Goals::boots(80),
        resources: Resources::boots_example(LEAGUE),
        ..Default::default()
    };
    let sword = Goals::sword();
    let preview = sample(|| {
        let item = read_item(example("sword82"))?;
        let checks = sword.eligibility(&item);
        ensure!(checks.len() == 6 && checks.iter().all(|e| e.allowed && !e.met));
        Ok(())
    })?;
    let solve = sample(|| {
        let report = analyze(home, LEAGUE, &boots, &req, &cancel)?;
        ensure!(report.proof.status == Status::Guaranteed && report.proof.cheapest);
        ensure!(
            report
                .proof
                .selected
                .context("Expected a route")?
                .worst
                .consumed
                .ex
                == Some(6.)
        );
        Ok(())
    })?;
    let route = analyze(home, LEAGUE, &boots, &req, &cancel)?
        .proof
        .selected
        .context("Expected a route")?;
    let mut changed = req.clone();
    changed.resources.quotes.insert("Desert Rune".into(), 8.);
    let reprice = sample(|| {
        let book = Book::read(home, LEAGUE, &changed.resources, 0, &cancel)?;
        let paths = replay(&boots, &changed, &route.proof, &book, &cancel)?;
        ensure!(paths.len() == 1 && paths[0].cost.consumed.ex == Some(12.));
        Ok(())
    })?;
    let rare = read_item(example("one-exalt"))?;
    let request = Request {
        goals: Goals::for_example("one-exalt"),
        ..Default::default()
    };
    let one = sample(|| {
        let view = analyze(home, LEAGUE, &rare, &request, &cancel)?
            .odds
            .exalt
            .context("Expected an Exalt comparison")?;
        ensure!(
            view.side_options.len() == 9
                && view.rows[0].mass.as_ref().is_some_and(|m| m.pool == 59675)
        );
        Ok(())
    })?;
    ensure!(
        home.read_dir()?.next().is_none(),
        "Offline planning wrote to the synthetic profile"
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "first_item_with_catalog_ms":load_ms, "sword_parse_and_tiers":preview,
            "boots_full_plan":solve, "new_book_and_proof_replay":reprice,
            "one_exalt_full_report":one
        }))?
    );
    Ok(())
}
