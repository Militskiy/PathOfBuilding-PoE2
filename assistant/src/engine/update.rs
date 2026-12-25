//! Selection changes only after the candidate passes a real import, reload and swap.
//! Existing workers own their argument bytes and never observe a mid-job switch.
use super::worker::Worker;
use crate::pack::{self, MAX_PACK, Revision, atomic_write, digest, millis, read_bounded};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Debug)]
pub struct Installation {
    pub baseline: PathBuf,
    pub directory: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub active: String,
    pub previous: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Switch {
    pub selected: Selection,
    pub revision: Revision,
    pub validation: super::Validation,
    pub stage_ms: f64,
    pub validation_ms: f64,
    pub switch_ms: f64,
}

/// Bytes and identity stay together from authentication through staging.
/// Only the worker opens the resulting file again, in a fresh process.
pub(crate) struct VerifiedPack {
    bytes: Vec<u8>,
    pub revision: Revision,
    pub hash: String,
}
impl VerifiedPack {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let checked = pack::verify(&bytes, &pack::trust_anchor()?)?;
        Ok(Self {
            bytes,
            revision: checked.revision,
            hash: checked.digest,
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
impl Installation {
    pub fn new(home: &Path) -> Result<Self> {
        Ok(Self::at(home, &std::env::current_exe()?))
    }
    pub(crate) fn at(home: &Path, exe: &Path) -> Self {
        let directory = home.join("engines");
        // Upgrading the host acquires a fresh baseline without changing the prior pair.
        let slot = crate::release::managed_slot(exe);
        Self {
            baseline: exe.with_file_name("baseline.pack"),
            directory: slot.map_or_else(|| directory.clone(), |id| directory.join(id)),
        }
    }
    pub(crate) fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.directory)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.directory.join("update.lock"))?;
        file.try_lock_exclusive()
            .context("An engine update is already in progress")?;
        Ok(file)
    }
    fn selection_path(&self) -> PathBuf {
        self.directory.join("selection.json")
    }
    pub fn selection(&self) -> Result<Selection> {
        let path = self.selection_path();
        if !path.try_exists()? {
            return Ok(Selection {
                active: "baseline".into(),
                previous: None,
            });
        }
        let selected: Selection = serde_json::from_slice(&read_bounded(&path, 512)?)?;
        self.resolve(&selected.active)?;
        if let Some(old) = &selected.previous {
            ensure!(old != &selected.active, "Duplicate engine selection");
            self.resolve(old)?;
        }
        Ok(selected)
    }
    pub(crate) fn resolve(&self, id: &str) -> Result<PathBuf> {
        if id == "baseline" {
            return Ok(self.baseline.clone());
        }
        ensure!(pack::is_hex(id, 64), "Invalid engine selection");
        Ok(self.directory.join(format!("{id}.pack")))
    }
    pub fn open(&self) -> Result<Worker> {
        self.open_id(&self.selection()?.active)
    }
    pub(super) fn open_id(&self, id: &str) -> Result<Worker> {
        let worker = Worker::spawn(&self.resolve(id)?)?;
        ensure!(
            id == "baseline" || worker.info.digest == id,
            "Engine contents changed"
        );
        Ok(worker)
    }
    /// Hold the selection through a snapshot save. The worker already verified
    /// the signature. Match the exact bytes that produced the displayed results.
    pub(crate) fn pin_for_save(&self, expected: &str) -> Result<File> {
        let guard = self.lock()?;
        let id = self.selection()?.active;
        ensure!(
            (id == "baseline" || id == expected)
                && digest(read_bounded(&self.resolve(&id)?, MAX_PACK)?) == expected,
            "The calculator changed. Refresh the character preview before saving."
        );
        Ok(guard)
    }
    pub fn inspect(path: &Path) -> Result<(String, Revision)> {
        let checked = pack::verify(&read_bounded(path, MAX_PACK)?, &pack::trust_anchor()?)?;
        crate::release::check_bundle(path, &checked)?;
        Ok((checked.digest, checked.revision))
    }
    pub fn install(&self, candidate: &Path, expected: Option<&str>) -> Result<Switch> {
        let start = Instant::now();
        let bytes = read_bounded(candidate, MAX_PACK)?;
        ensure!(
            expected.is_none_or(|pin| pin == digest(&bytes)),
            "Update changed since preview"
        );
        self.install_checked(VerifiedPack::from_bytes(bytes)?, None, start)
    }
    pub(crate) fn install_checked(
        &self,
        checked: VerifiedPack,
        prior: Option<&Selection>,
        start: Instant,
    ) -> Result<Switch> {
        let _lock = self.lock()?;
        let selection = self.selection()?;
        ensure!(
            prior.is_none_or(|old| &selection == old),
            "Engine changed. Check for updates again."
        );
        let VerifiedPack {
            bytes, hash: id, ..
        } = checked;
        let destination = self.resolve(&id)?;
        if !destination.try_exists()? || digest(read_bounded(&destination, MAX_PACK)?) != id {
            atomic_write(&destination, &bytes)?;
        }
        self.activate(selection, id, millis(start))
    }
    pub fn rollback(&self) -> Result<Switch> {
        self.rollback_checked(None)
    }
    pub(crate) fn rollback_checked(&self, expected: Option<&str>) -> Result<Switch> {
        let _lock = self.lock()?;
        let selected = self.selection()?;
        let id = selected
            .previous
            .clone()
            .context("No previous engine available")?;
        if let Some(expected) = expected {
            ensure!(
                Self::inspect(&self.resolve(&id)?)?.0 == expected,
                "The previous calculator has changed. Check Recovery again."
            );
        }
        self.activate(selected, id, 0.)
    }
    pub fn recover_baseline(&self) -> Result<Switch> {
        let _lock = self.lock()?;
        let selected = self.selection().unwrap_or_else(|_| Selection {
            active: "baseline".into(),
            previous: None,
        });
        self.activate(selected, "baseline".into(), 0.)
    }
    /// Called only after probing this specific target host's authenticated
    /// baseline, while holding the target's calculator lock.
    pub(crate) fn repair_selector(&self) -> Result<()> {
        let selected = Selection {
            active: "baseline".into(),
            previous: None,
        };
        atomic_write(&self.selection_path(), &serde_json::to_vec(&selected)?)
            .context("Cannot restore calculator selection")
    }
    fn activate(&self, old: Selection, id: String, stage_ms: f64) -> Result<Switch> {
        let start = Instant::now();
        let mut candidate = self.open_id(&id)?;
        let validation = candidate.validate()?;
        let validation_ms = millis(start);
        let start = Instant::now();
        let selected = if old.active == id {
            old
        } else {
            // A corrupted previous selection is not a recovery candidate.
            let previous = match Self::inspect(&self.resolve(&old.active)?) {
                Ok((hash, _)) if old.active == "baseline" || hash == old.active => Some(old.active),
                _ => old.previous.filter(|prev| prev != &id),
            };
            Selection {
                active: id,
                previous,
            }
        };
        let metadata = serde_json::to_vec(&selected)?;
        if metadata.len() > 512 {
            bail!("Selection too large")
        }
        let commit = Instant::now();
        atomic_write(&self.selection_path(), &metadata)?;
        let switch_ms = millis(commit);
        Ok(Switch {
            selected,
            revision: candidate.info.revision,
            validation,
            stage_ms: stage_ms + millis(start) - switch_ms,
            validation_ms,
            switch_ms,
        })
    }
}
