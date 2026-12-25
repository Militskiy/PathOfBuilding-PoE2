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

impl Installation {
    pub fn new(home: &Path) -> Result<Self> {
        Ok(Self {
            baseline: std::env::current_exe()?.with_file_name("baseline.pack"),
            directory: home.join("engines"),
        })
    }
    fn lock(&self) -> Result<File> {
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
            self.resolve(old)?;
        }
        Ok(selected)
    }
    fn resolve(&self, id: &str) -> Result<PathBuf> {
        if id == "baseline" {
            return Ok(self.baseline.clone());
        }
        ensure!(pack::is_hex(id, 64), "Invalid engine selection");
        Ok(self.directory.join(format!("{id}.pack")))
    }
    pub fn open(&self) -> Result<Worker> {
        self.open_id(&self.selection()?.active)
    }
    fn open_id(&self, id: &str) -> Result<Worker> {
        let worker = Worker::spawn(&self.resolve(id)?)?;
        ensure!(
            id == "baseline" || worker.info.digest == id,
            "Engine contents changed"
        );
        Ok(worker)
    }
    pub fn inspect(path: &Path) -> Result<(String, Revision)> {
        let checked = pack::verify(&read_bounded(path, MAX_PACK)?, &pack::trust_anchor()?)?;
        Ok((checked.digest, checked.revision))
    }
    pub fn install(&self, candidate: &Path, expected: Option<&str>) -> Result<Switch> {
        let _lock = self.lock()?;
        let start = Instant::now();
        let selection = self.selection()?;
        let bytes = read_bounded(candidate, MAX_PACK)?;
        let id = digest(&bytes);
        ensure!(
            expected.is_none_or(|pin| pin == id),
            "Update changed since preview"
        );
        pack::verify(&bytes, &pack::trust_anchor()?)?;
        let destination = self.resolve(&id)?;
        if !destination.try_exists()? || digest(read_bounded(&destination, MAX_PACK)?) != id {
            atomic_write(&destination, &bytes)?;
        }
        self.activate(selection, id, millis(start))
    }
    pub fn rollback(&self) -> Result<Switch> {
        let _lock = self.lock()?;
        let selected = self.selection()?;
        let id = selected
            .previous
            .clone()
            .context("No previous engine available")?;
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
