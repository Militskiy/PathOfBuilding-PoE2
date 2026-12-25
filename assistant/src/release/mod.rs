//! A single update check for the signed Windows application and its independent calculator.
pub mod manifest;
mod program;
mod source;

use crate::{
    engine::{
        self,
        update::{Installation, Selection, Switch, VerifiedPack},
    },
    pack::{self, Revision, digest},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use manifest::{Manifest, version};
use program::Program;
pub(crate) use program::managed_slot;
#[cfg(test)]
pub(crate) use program::verified_test_host;
pub use program::{Launch, bootstrap};
use serde::Serialize;
use source::{Signed, Source};
use std::{fs, path::Path, time::Instant};

pub(crate) fn regular(metadata: &fs::Metadata) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Links and reparse points are not release files"
        );
    }
    ensure!(
        !metadata.is_symlink() && (metadata.is_file() || metadata.is_dir()),
        "Expected a local release file"
    );
    Ok(())
}

pub const HOST: &str = env!("CARGO_PKG_VERSION");

/// The installed baseline is one *specific* signed calculator. A standalone
/// pack with a valid signature can only replace it through the selector.
/// Inspect the signed inventory on first use, leaving Quick Loot independent.
pub(crate) fn check_bundle(path: &Path, checked: &pack::Verified) -> Result<()> {
    use manifest::{BASELINE, INDEX};
    if !path
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(BASELINE))
    {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    if exe
        .parent()
        .context("Application directory unavailable")?
        .canonicalize()?
        != std::path::absolute(path)?
            .parent()
            .context("Calculator directory unavailable")?
            .canonicalize()?
    {
        return Ok(()); // A maintainer can inspect or test a separate release directory.
    }
    if option_env!("POB2_EXPECT_INVENTORY") != Some("1")
        && !path.with_file_name(INDEX).try_exists()?
    {
        return Ok(());
    }
    let host = Program::here()?;
    let index = host
        .index(&host.running)
        .context("The signed inventory is unavailable. Restore the complete application folder.")?;
    ensure!(
        index.application.as_deref() == Some(HOST)
            && index.files[0].sha256 == checked.digest
            && index.engine == checked.revision,
        "The bundled calculator differs from the signed release. Restore the complete application folder."
    );
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct Installed {
    pub hash: String,
    pub revision: Revision,
}
impl Installed {
    fn inspect(install: &Installation, id: &str) -> Result<Self> {
        let (hash, revision) = Installation::inspect(&install.resolve(id)?)?;
        ensure!(
            id == "baseline" || id == hash,
            "The selected calculator has changed"
        );
        Ok(Self { hash, revision })
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Restore {
    pub id: String,
    pub version: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub application: &'static str,
    pub active: Option<Installed>,
    pub previous: Option<Installed>,
    pub previous_application: Option<Restore>,
    pub installed_application: Option<String>,
    pub can_recover_program: bool,
    pub warnings: Vec<String>,
}

pub fn status(home: &Path) -> Result<Status> {
    let program = Program::here()?;
    let install = Installation::new(home)?;
    let mut warnings = Vec::new();
    let mut previous_application = None;
    let mut installed_application = None;
    let has_install = program.versions_exist();
    match program.selection() {
        Ok(pair) => {
            if pair.active != program.running {
                installed_application = program
                    .verify(&pair.active, true)
                    .ok()
                    .and_then(|index| index.application);
                if installed_application.is_none() {
                    warnings
                        .push("Application unavailable. Restore the original installation.".into());
                }
            }
            if let Some(id) = &pair.previous {
                match program
                    .verify(id, true)
                    .ok()
                    .and_then(|index| index.application)
                {
                    Some(version) => {
                        previous_application = Some(Restore {
                            id: id.clone(),
                            version,
                        })
                    }
                    None => warnings.push("The previous application failed verification.".into()),
                }
            }
        }
        Err(_) => warnings.push(
            "The application selection is damaged. Restore the original installation.".into(),
        ),
    }
    let mut active = None;
    let mut previous = None;
    match install.selection() {
        Ok(selected) => {
            match Installed::inspect(&install, &selected.active) {
                Ok(current) => active = Some(current),
                Err(e) => warnings.push(format!("Calculator unavailable. {e}")),
            }
            if let Some(ref id) = selected.previous {
                match Installed::inspect(&install, id) {
                    Ok(old) => previous = Some(old),
                    Err(_) => warnings.push("The previous calculator failed verification.".into()),
                }
            }
        }
        Err(_) => {
            warnings.push("Calculator selection damaged. Restore the bundled calculator.".into())
        }
    }
    Ok(Status {
        application: HOST,
        active,
        previous,
        previous_application,
        installed_application,
        can_recover_program: has_install && program.verify("original", true).is_ok(),
        warnings,
    })
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Engine,
    Application,
}

#[derive(Clone, Debug, Serialize)]
pub struct Proposal {
    pub kind: Kind,
    pub application: Option<String>,
    pub engine: Revision,
    pub bytes: usize,
    pub receipt: String,
    pub checked_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub installed: Status,
    pub proposal: Option<Proposal>,
    pub message: String,
}
/// An older installation of the same version may have its own selected
/// calculator. Include that choice in the preview and in the receipt.
#[derive(Serialize, PartialEq, Eq)]
enum Target {
    Keep(Selection),
    Repair,
}
impl Target {
    fn inspect(slot: &Installation, package: &Revision) -> (Self, Revision) {
        if let Ok(selection) = slot.selection() {
            if selection.active == "baseline" {
                return (Self::Keep(selection), package.clone());
            }
            if let Ok(saved) = Installed::inspect(slot, &selection.active)
                && saved.revision.host_major == package.host_major
                && saved.revision.bridge == package.bridge
                && saved.revision.runtime == package.runtime
            {
                return (Self::Keep(selection), saved.revision);
            }
        }
        (Self::Repair, package.clone())
    }
}
struct Candidate {
    proposal: Proposal,
    target: Option<Target>,
    selection: Selection,
    index: Manifest,
    signed: Signed,
    source: Source,
}
fn find(
    home: &Path,
    program: &Program,
    input: Option<&Path>,
) -> Result<(Option<Candidate>, String)> {
    ensure!(
        program.selection()?.active == program.running,
        "Close and reopen the application to use your selection."
    );
    let Some(source) = Source::from_input(&program.root, input)? else {
        return Ok((None,"Offline build. Choose a signed release folder or a .pack file to check a local update.".into()));
    };
    let (index, signed) = source.index()?;
    let install = Installation::new(home)?;
    let selection = install.selection()?;
    let kind = if let Some(new) = &index.application {
        let v = version(new)?;
        let current = version(HOST)?;
        if v < current {
            bail!(
                "This application release is older. Use Recovery to return to a previous version."
            )
        }
        if v == current {
            ensure!(
                digest(pack::read_bounded(
                    &std::env::current_exe()?,
                    manifest::FILES[1].1
                )?) == index.files[1].sha256,
                "This release uses another build of the same version. Choose a newer signed release."
            );
            // Re-checking the installed full release must never replace a newer,
            // independently selected engine with the original baseline.
            return Ok((None,"This application version is already installed. Your calculator selection is unchanged.".into()));
        }
        Kind::Application
    } else {
        index.engine.check_compatibility()?;
        if Installed::inspect(&install, &selection.active)
            .is_ok_and(|v| v.hash == index.files[0].sha256)
        {
            return Ok((None, "This calculator is already active.".into()));
        }
        Kind::Engine
    };
    let signed_id = digest(signed.as_slice());
    let (target, engine, message) = if kind == Kind::Application {
        let path = program.directory(&signed_id)?.join(manifest::PROGRAM);
        let slot = Installation::at(home, &path);
        let (target, engine) = Target::inspect(&slot, &index.engine);
        let note = match &target {
            Target::Repair => {
                "The saved calculator for this version is unavailable. Install will restore its signed bundle."
            }
            Target::Keep(s) if s.active != "baseline" => {
                "Reusing the independently selected calculator for this application version."
            }
            _ => "This application will use the bundled calculator shown below.",
        };
        (Some(target), engine, note)
    } else {
        (
            None,
            index.engine.clone(),
            "Signature checked. Review the proposed change before installing.",
        )
    };
    let receipt = digest(serde_json::to_vec(&(
        signed_id,
        &target,
        HOST,
        &program.running,
        &selection,
    ))?);
    let bytes = index.files.iter().map(|f| f.size).sum();
    let proposal = Proposal {
        kind,
        application: index.application.clone(),
        engine,
        receipt,
        bytes,
        checked_at: storage::now(),
    };
    Ok((
        Some(Candidate {
            proposal,
            target,
            selection,
            index,
            signed,
            source,
        }),
        message.into(),
    ))
}
pub fn check(home: &Path, input: Option<&Path>) -> Result<Check> {
    let installed = status(home)?;
    let (candidate, message) = find(home, &Program::here()?, input)?;
    Ok(Check {
        installed,
        proposal: candidate.map(|c| c.proposal),
        message,
    })
}

#[derive(Serialize)]
pub struct Applied {
    pub message: String,
    pub restart: bool,
    pub calculator: Option<Switch>,
    pub elapsed_ms: f64,
}
impl Applied {
    pub fn engine(s: Switch, start: Instant) -> Self {
        Self {
            message: format!(
                "Calculator {} is active. The import, swap and restore checks passed.",
                s.revision.version
            ),
            restart: false,
            calculator: Some(s),
            elapsed_ms: pack::millis(start),
        }
    }
    fn native(version: String, start: Instant) -> Self {
        Self {
            message: format!(
                "Application {version} passed verification. Close and reopen the application to use it."
            ),
            restart: true,
            calculator: None,
            elapsed_ms: pack::millis(start),
        }
    }
}
/// Host-level lock for direct calculator recovery and local installation.
/// A plain Cargo build has no native installation to guard.
pub(crate) fn guard_engine_switch() -> Result<Option<fs::File>> {
    let program = Program::here()?;
    if option_env!("POB2_EXPECT_INVENTORY") == Some("1") || program.versions_exist() {
        return program.lock_current().map(Some);
    }
    Ok(None)
}
pub fn install(home: &Path, input: Option<&Path>, receipt: &str) -> Result<Applied> {
    let start = Instant::now();
    let program = Program::here()?;
    let (candidate, message) = find(home, &program, input)?;
    let candidate = candidate.context(message)?;
    ensure!(
        candidate.proposal.receipt == receipt,
        "The proposal has changed. Check for updates again."
    );
    match candidate.proposal.kind {
        Kind::Engine => {
            let file = &candidate.index.files[0];
            let verified = match candidate.signed {
                Signed::Pack(pack) => *pack,
                Signed::Inventory(_) => VerifiedPack::from_bytes(candidate.source.artifact(file)?)?,
            };
            ensure!(
                verified.hash == file.sha256 && verified.revision == candidate.index.engine,
                "Release and calculator revisions differ"
            );
            let _host = program.lock_current()?;
            let result = Installation::new(home)?.install_checked(
                verified,
                Some(&candidate.selection),
                start,
            )?;
            Ok(Applied::engine(result, start))
        }
        Kind::Application => Ok(Applied::native(program.install(home, &candidate)?, start)),
    }
}

pub fn restore(home: &Path, expected: Option<&str>) -> Result<Applied> {
    let start = Instant::now();
    let host = Program::here()?;
    let version = match expected {
        Some(id) => host.restore(home, id)?,
        None => host.recover(home)?,
    };
    Ok(Applied::native(version, start))
}

#[derive(Serialize)]
pub struct Verification {
    pub application: &'static str,
    pub native_manifest: bool,
    pub engine: engine::Info,
    pub result: engine::Validation,
}

pub fn verify(home: &Path) -> Result<Verification> {
    let program = Program::here()?;
    let selected = program.selection()?;
    ensure!(
        selected.active == program.running,
        "The selected application is unavailable or awaiting restart. Check Recovery."
    );
    let installed = program
        .directory(&program.running)?
        .join(manifest::INDEX)
        .try_exists()?;
    ensure!(
        installed || option_env!("POB2_EXPECT_INVENTORY") != Some("1"),
        "The signed file inventory is missing. Extract the full application again."
    );
    if installed {
        let index = program.verify(&program.running, true)?;
        ensure!(
            index.application.as_deref() == Some(HOST),
            "Incorrect application version"
        );
    }
    let mut worker = Installation::new(home)?.open()?;
    let result = worker.validate()?;
    Ok(Verification {
        application: HOST,
        native_manifest: installed,
        engine: worker.info,
        result,
    })
}
