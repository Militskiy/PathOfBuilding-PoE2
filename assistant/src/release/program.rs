//! Native updates use a sibling directory and an atomic selector. The initially
//! extracted launcher stays immutable. No executable can be selected from a data home.
use super::{Candidate, Target, manifest::*, regular, source::Source};
use crate::{
    engine::{self, update::Installation},
    pack::{atomic_write, digest, is_hex, read_bounded},
};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const ORIGINAL: &str = "original";
const VERSIONS: &str = ".versions";

pub fn managed_slot(exe: &Path) -> Option<&str> {
    let dir = exe.parent()?;
    let name = dir.file_name()?.to_str()?;
    (is_hex(name, 64) && dir.parent()?.file_name()? == VERSIONS).then_some(name)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub active: String,
    pub previous: Option<String>,
}
impl Default for Pair {
    fn default() -> Self {
        Self {
            active: ORIGINAL.to_string(),
            previous: None,
        }
    }
}
#[derive(Debug)]
pub(super) struct Program {
    pub root: PathBuf,
    pub running: String,
}
enum Activation<'a> {
    Install(&'a Target),
    Restore,
    Recover,
}
struct Checked {
    _host: File,
    _engine: File,
    version: String,
}
impl Program {
    pub fn here() -> Result<Self> {
        let exe = env::current_exe()?;
        let running = managed_slot(&exe);
        let folder = exe.parent().context("Missing program directory")?;
        let root = if running.is_some() {
            folder
                .ancestors()
                .nth(2)
                .context("Invalid program directory")?
        } else {
            folder
        };
        Ok(Self {
            root: root.into(),
            running: running.unwrap_or(ORIGINAL).to_string(),
        })
    }
    fn versions(&self) -> PathBuf {
        self.root.join(VERSIONS)
    }
    pub fn versions_exist(&self) -> bool {
        self.versions().is_dir()
    }
    fn marker(&self) -> PathBuf {
        self.versions().join("current.json")
    }
    pub fn directory(&self, id: &str) -> Result<PathBuf> {
        if id == ORIGINAL {
            return Ok(self.root.clone());
        }
        ensure!(is_hex(id, 64), "Invalid application selection");
        Ok(self.versions().join(id))
    }
    pub fn selection(&self) -> Result<Pair> {
        if !self.versions().try_exists()? {
            return Ok(Pair::default());
        }
        regular(&fs::symlink_metadata(self.versions())?)?;
        let path = self.marker();
        if !path.try_exists()? {
            return Ok(Pair::default());
        }
        regular(&fs::symlink_metadata(&path)?)?;
        let result: Pair = serde_json::from_slice(&read_bounded(&path, 512)?)
            .context("Application selection damaged. Use Recovery.")?;
        self.directory(&result.active)?;
        if let Some(previous) = &result.previous {
            ensure!(previous != &result.active, "Invalid previous application");
            self.directory(previous)?;
        }
        Ok(result)
    }
    fn lock(&self) -> Result<File> {
        let dir = self.versions();
        if !dir.try_exists()? {
            fs::create_dir(&dir).context("Extract the application in a writable folder first")?
        }
        regular(&fs::symlink_metadata(&dir)?)?;
        let path = dir.join("switch.lock");
        if path.try_exists()? {
            regular(&fs::symlink_metadata(&path)?)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock_exclusive()
            .context("Another application update is in progress")?;
        Ok(file)
    }
    // All combined updates take the application lock first, followed by
    // the running calculator and then any inactive target calculator.
    pub(super) fn lock_current(&self) -> Result<File> {
        let guard = self.lock()?;
        ensure!(
            self.selection()?.active == self.running,
            "The application changed. Restart and check again."
        );
        Ok(guard)
    }
    pub fn index(&self, id: &str) -> Result<Manifest> {
        let dir = self.directory(id)?;
        regular(&fs::symlink_metadata(&dir)?)?;
        let path = dir.join(INDEX);
        regular(&fs::symlink_metadata(&path)?)?;
        let bytes = read_bounded(&path, MAX_INDEX)?;
        ensure!(
            id == ORIGINAL || digest(&bytes) == id,
            "Installed manifest changed"
        );
        let index = Manifest::decode(&bytes, &authority()?)?;
        ensure!(index.application.is_some(), "Missing native application");
        Ok(index)
    }
    pub fn verify(&self, id: &str, all: bool) -> Result<Manifest> {
        let index = self.index(id)?;
        let dir = self.directory(id)?;
        if id != ORIGINAL {
            for part in fs::read_dir(&dir)? {
                let part = part?;
                ensure!(
                    part.file_name() == INDEX
                        || FILES.iter().any(|(name, _)| part.file_name() == *name),
                    "Unexpected file in installed version"
                );
                regular(&fs::symlink_metadata(part.path())?)?;
                ensure!(
                    part.file_type()?.is_file(),
                    "Unexpected directory in installed version"
                );
            }
        }
        for f in &index.files {
            if all || f.name == PROGRAM {
                let path = dir.join(&f.name);
                regular(&fs::symlink_metadata(&path)?)?;
                f.verify(&read_bounded(&path, f.size)?)?;
            }
        }
        Ok(index)
    }

    /// The target is verified again immediately before use. On Windows this handle
    /// blocks writes and replacement between the final hash and CreateProcess.
    fn pinned(&self, id: &str, all: bool) -> Result<(File, Manifest, PathBuf)> {
        let path = self.directory(id)?.join(PROGRAM);
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        let hold = options.open(&path)?;
        let info = self.verify(id, all)?;
        Ok((hold, info, path))
    }
    fn stage(&self, feed: &Source, index: &Manifest, bytes: &[u8]) -> Result<String> {
        let id = digest(bytes);
        let target = self.directory(&id)?;
        let existing = target.try_exists()?;
        if existing {
            let metadata = fs::symlink_metadata(&target)?;
            regular(&metadata)?;
            ensure!(
                metadata.is_dir(),
                "Installed version must be a regular directory"
            );
            if self.verify(&id, true).is_ok() {
                return Ok(id);
            }
        }
        let staging = tempfile::Builder::new()
            .prefix("staging-")
            .tempdir_in(self.versions())?;
        for f in &index.files {
            atomic_write(&staging.path().join(&f.name), &feed.artifact(f)?)?;
        }
        atomic_write(&staging.path().join(INDEX), bytes)?;
        if existing {
            // Preserve a damaged, inactive install for inspection. Never write into it.
            let saved = tempfile::Builder::new()
                .prefix("rejected-")
                .tempdir_in(self.versions())?
                .keep();
            fs::rename(&target, saved.join(&id))
                .context("Close the damaged application before repairing it")?;
        }
        fs::rename(staging.path(), target).context("Cannot finish staging the application")?;
        Ok(id)
    }
    /// Validate the calculator in the candidate host even for a bridge protocol
    /// unknown to this host. Do not start a UI, use an account or open a player DB.
    fn validate(&self, id: &str, home: &Path, mode: Activation<'_>) -> Result<Checked> {
        let (host, index, exe) = self.pinned(id, true)?;
        let install = Installation::at(home, &exe);
        let lock = install.lock()?;
        Self::probe(&exe, &install.baseline, &index, "baseline")?;
        if let Activation::Install(expected) = &mode {
            let (current, _) = Target::inspect(&install, &index.engine);
            ensure!(
                *expected == &current,
                "The proposed calculator changed. Check for updates again."
            );
        }
        let check_selected = || -> Result<()> {
            let selected = install.selection()?;
            if selected.active != "baseline" {
                Self::probe(
                    &exe,
                    &install.resolve(&selected.active)?,
                    &index,
                    &selected.active,
                )?;
            }
            Ok(())
        };
        match mode {
            Activation::Install(Target::Repair) => install.repair_selector()?,
            // Explicit original recovery can still use the verified bundle
            // when a missing or damaged independent pack blocks normal rollback.
            Activation::Recover if check_selected().is_err() => install.repair_selector()?,
            Activation::Recover => {}
            _ => check_selected().context("Cannot validate the saved calculator. Restore the original installation from Recovery.")?,
        }
        Ok(Checked {
            _host: host,
            _engine: lock,
            version: index.application.context("No application version")?,
        })
    }
    fn probe(exe: &Path, pack: &Path, index: &Manifest, active: &str) -> Result<()> {
        let mut cmd = engine::worker::child_command(exe)?;
        cmd.arg("--self-test").arg(
            pack.canonicalize()
                .context("Calculator unavailable in the new application")?,
        );
        let mut child = cmd
            .spawn()
            .context("Unable to run application verification")?;
        let reader = child
            .stdout
            .take()
            .context("Missing verification channel")?;
        let output = std::thread::spawn(move || {
            let mut data = Vec::new();
            reader
                .take(64 * 1024 + 1)
                .read_to_end(&mut data)
                .map(|_| data)
        });
        let start = Instant::now();
        let code = loop {
            if let Some(code) = child.try_wait()? {
                break code;
            }
            if start.elapsed() > Duration::from_secs(120) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Application verification timed out")
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        ensure!(
            code.success(),
            "The proposed application failed its calculator checks"
        );
        let data = output
            .join()
            .map_err(|_| anyhow::anyhow!("Verification interrupted"))??;
        ensure!(data.len() <= 64 * 1024, "Unexpected verification output");
        #[derive(Deserialize)]
        struct Answer {
            application: String,
            engine: engine::Info,
            result: engine::Validation,
        }
        let reply: Answer = serde_json::from_slice(&data)?;
        ensure!(
            index.application.as_ref() == Some(&reply.application),
            "Application version differs from the signed manifest"
        );
        if active == "baseline" {
            ensure!(
                reply.engine.digest == index.files[0].sha256
                    && reply.engine.revision == index.engine,
                "Wrong bundled engine"
            );
        } else {
            ensure!(reply.engine.digest == active, "Selected engine changed");
        }
        ensure!(
            reply.result.life == [Some(71.), Some(101.), Some(71.)]
                && reply.result.other == "Spark",
            "Unexpected calculator results"
        );
        Ok(())
    }
    fn activate(
        &self,
        home: &Path,
        current: Pair,
        id: String,
        mode: Activation<'_>,
    ) -> Result<String> {
        let target = self.validate(&id, home, mode)?;
        ensure!(
            self.selection()? == current,
            "An application switch intervened"
        );
        let next = Pair {
            active: id,
            previous: Some(current.active),
        };
        atomic_write(&self.marker(), &serde_json::to_vec(&next)?)?;
        Ok(target.version)
    }
    pub(super) fn install(&self, home: &Path, candidate: &Candidate) -> Result<String> {
        let source = &candidate.source;
        let index = &candidate.index;
        let bytes = candidate.signed.as_slice();
        let target = candidate
            .target
            .as_ref()
            .context("Missing calculator choice")?;
        let _lock = self.lock_current()?;
        let pair = self.selection()?;
        let running = Installation::new(home)?;
        let _engine = running.lock()?;
        ensure!(
            running.selection()? == candidate.selection,
            "Current calculator changed. Check for updates again."
        );
        ensure!(
            Manifest::decode(bytes, &authority()?)? == *index,
            "Release changed"
        );
        let new = version(
            index
                .application
                .as_deref()
                .context("Missing application")?,
        )?;
        ensure!(
            new > version(env!("CARGO_PKG_VERSION"))?,
            "Choose a newer application version or use Recovery"
        );
        let original = self.verify(&pair.active, true)?;
        ensure!(
            original.application.as_deref() == Some(env!("CARGO_PKG_VERSION")),
            "Reinstall the original signed application first"
        );
        let id = self.stage(source, index, bytes)?;
        self.activate(home, pair, id, Activation::Install(target))
    }
    pub fn restore(&self, home: &Path, expected: &str) -> Result<String> {
        let _lock = self.lock()?;
        let pair = self.selection()?;
        ensure!(
            pair.previous.as_deref() == Some(expected),
            "Check the previous application again"
        );
        self.activate(home, pair, expected.to_string(), Activation::Restore)
    }
    pub fn recover(&self, home: &Path) -> Result<String> {
        let _lock = self.lock()?;
        let target = self.validate(ORIGINAL, home, Activation::Recover)?;
        let previous = self
            .selection()
            .ok()
            .and_then(|p| {
                if p.active == ORIGINAL {
                    p.previous
                } else {
                    Some(p.active)
                }
            })
            .filter(|id| self.verify(id, true).is_ok());
        let next = Pair {
            previous,
            ..Default::default()
        };
        atomic_write(&self.marker(), &serde_json::to_vec(&next)?)?;
        Ok(target.version)
    }
}

pub enum Launch {
    Here,
    Damaged,
    Forwarded(i32),
}
pub fn bootstrap() -> Result<Launch> {
    let program = Program::here()?;
    let Ok(pair) = program.selection() else {
        return Ok(Launch::Damaged);
    };
    if pair.active == program.running {
        return Ok(Launch::Here);
    }
    let Ok((_hold, _, path)) = program.pinned(&pair.active, false) else {
        return Ok(Launch::Damaged);
    };
    let mut launch = Command::new(path.canonicalize()?);
    launch.args(env::args_os().skip(1));
    #[cfg(windows)]
    if env::args_os().len() == 1 {
        use std::os::windows::process::CommandExt;
        launch.creation_flags(0x08000000);
    }
    let Ok(code) = launch.status() else {
        return Ok(Launch::Damaged);
    };
    Ok(Launch::Forwarded(code.code().unwrap_or(1)))
}

#[cfg(test)]
pub(crate) fn verified_test_host() -> Result<(File, Manifest, PathBuf)> {
    let path = env::var_os("POB2_TEST_RELEASE").context("Extract a test package first")?;
    let host = Program {
        root: path.into(),
        running: ORIGINAL.to_owned(),
    };
    host.pinned(ORIGINAL, true)
}
