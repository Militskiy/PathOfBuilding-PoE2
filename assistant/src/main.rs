use anyhow::{Context, Result};
use pob2_optimizer::engine::{
    audit,
    worker::{self, Worker},
};
use pob2_optimizer::release::{self, Launch};
use std::{env, path::PathBuf};
fn main() -> Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::System::LibraryLoader::{
            LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
        };
        // SAFETY: this process has no external runtime or per-user DLL directories.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }?;
    }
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
            serde_json::json!({"application":release::HOST,"engine":engine.info,"result":result})
        );
    } else {
        use clap::Parser;
        #[cfg(windows)]
        if command.is_empty() {
            use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
            let mut ids = [0_u32; 2];
            // SAFETY: detach only the console created for this invocation.
            unsafe {
                if GetConsoleProcessList(&mut ids) == 1 {
                    let _ = FreeConsole();
                }
            }
        }
        let damaged = match release::bootstrap()? {
            Launch::Here => false,
            Launch::Damaged => true,
            Launch::Forwarded(code) => std::process::exit(code),
        };
        let cli = pob2_optimizer::cli::Cli::parse();
        if cli.command.is_none() {
            let home = match cli.home {
                Some(home) => home,
                None => pob2_optimizer::storage::default_home()?,
            };
            return pob2_optimizer::desktop::launch_with_recovery(home, damaged);
        }
        if damaged {
            eprintln!("Using the original application. Check the update selection in Recovery.");
        }
        let mut after = None;
        let output = cli.dispatch(&mut after)?;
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
