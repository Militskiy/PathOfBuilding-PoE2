use anyhow::{Context, Result, bail};
use pob2_optimizer::engine::{
    audit,
    update::Installation,
    worker::{self, Worker},
};
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    if command == "--engine-worker" {
        return worker::serve(&PathBuf::from(args.next().context("Missing worker pack")?));
    }
    let mut path = || args.next().map(PathBuf::from).context("Expected a path");
    if command == "--engine-audit" {
        println!("{}", audit::audit(&path()?, &path()?, &path()?)?);
    } else if command == "--self-test" {
        let mut engine =
            Worker::spawn(&path().unwrap_or(env::current_exe()?.with_file_name("baseline.pack")))?;
        let result = engine.validate()?;
        println!(
            "{}",
            serde_json::json!({"engine":engine.info,"result":result})
        );
    } else if command == "engine" {
        let action = path()?;
        let install = Installation::new(&path()?)?;
        let value = match action.to_str() {
            Some("install") => serde_json::to_value(install.install(&path()?, None)?)?,
            Some("rollback") => serde_json::to_value(install.rollback()?)?,
            Some("recover") => serde_json::to_value(install.recover_baseline()?)?,
            Some("status") => serde_json::to_value(install.selection()?)?,
            Some("verify") => serde_json::to_value(install.open()?.validate()?)?,
            _ => bail!("Expected engine status, verify, install, rollback or recover"),
        };
        println!("{value}");
    } else {
        use clap::Parser;
        let mut after = None;
        let output = pob2_optimizer::cli::Cli::parse().dispatch(&mut after)?;
        if !output.is_empty() {
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            writeln!(out, "{output}")?;
            out.flush()?;
        }
        if let Some(refresh) = after
            && refresh.launch().is_err()
        {
            eprintln!("Market refresh could not start. Retry from Market Cache.");
        }
    };
    Ok(())
}
