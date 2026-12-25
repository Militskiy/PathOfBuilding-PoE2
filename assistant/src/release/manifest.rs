//! The site cannot select file names. The release key signs the complete inventory.
//! Authorizing a Lua pack alone never authorizes installation of a native binary.
use crate::pack::{self, Revision, digest, is_hex, read_bounded};
use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const PROGRAM: &str = "pob2-optimizer.exe";
pub const BASELINE: &str = "baseline.pack";
pub const INDEX: &str = "release.p2";
pub const MAGIC: &[u8; 8] = b"P2DIST01";
pub const MAX_INDEX: usize = 16 * 1024;
pub const FILES: [(&str, usize); 5] = [
    (BASELINE, pack::MAX_PACK),
    (PROGRAM, 96 << 20),
    ("README.txt", 64 << 10),
    ("LICENSE.md", 2 << 20),
    ("THIRD-PARTY.txt", 16 << 20),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub name: String,
    pub size: usize,
    pub sha256: String,
}
impl Artifact {
    pub fn from_bytes(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.to_string(),
            size: data.len(),
            sha256: digest(data),
        }
    }
    pub fn verify(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() == self.size && digest(bytes) == self.sha256,
            "Checksum failed for {}",
            self.name
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Absent for an independently replaceable calculator.
    pub application: Option<String>,
    pub engine: Revision,
    pub files: Vec<Artifact>,
}

pub fn version(value: &str) -> Result<[u32; 3]> {
    let parts: Vec<_> = value.split('.').collect();
    ensure!(
        parts.len() == 3
            && parts.iter().all(|n| !n.is_empty()
                && n.len() <= 9
                && n.bytes().all(|c| c.is_ascii_digit())
                && (*n == "0" || !n.starts_with('0'))),
        "Expected a stable three-part application version"
    );
    Ok([parts[0].parse()?, parts[1].parse()?, parts[2].parse()?])
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        self.engine.check_identity()?;
        ensure!(
            self.engine.platform == pack::PLATFORM,
            "This download targets another platform"
        );
        let count = if let Some(app) = &self.application {
            ensure!(
                version(app)?[0] == self.engine.host_major,
                "Application and engine disagree"
            );
            FILES.len()
        } else {
            self.engine.check_compatibility()?;
            1
        };
        ensure!(
            self.files.len() == count,
            "Incomplete or unexpected release inventory"
        );
        for (f, (name, limit)) in self.files.iter().zip(FILES) {
            ensure!(
                f.name == name && (1..=limit).contains(&f.size) && is_hex(&f.sha256, 64),
                "Invalid release file"
            );
        }
        Ok(())
    }

    pub fn inspect(folder: &Path, application: Option<String>) -> Result<Self> {
        let count = if application.is_some() {
            FILES.len()
        } else {
            1
        };
        let files = FILES
            .iter()
            .take(count)
            .map(|&(name, limit)| {
                Ok(Artifact::from_bytes(
                    name,
                    &read_bounded(&folder.join(name), limit)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let raw = read_bounded(&folder.join(BASELINE), pack::MAX_PACK)?;
        let verified = pack::verify(&raw, &pack::trust_anchor()?)?;
        ensure!(
            verified.digest == files[0].sha256,
            "Calculator changed during packaging"
        );
        // Scanning the compressed envelope alone misses strings in individual Lua
        // sources. Run this maintainer-only audit before signing the inventory.
        let mut private = vec![
            r"[a-z]:[/\\]+(?:users|msys64|temp)[/\\]".into(),
            r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----".into(),
            r"(?:authorization:\s*bearer\s+|poesessid=)[A-Za-z0-9._+/=-]{12,}".into(),
        ];
        for name in ["USERPROFILE", "CARGO_HOME", "CARGO_TARGET_DIR"] {
            if let Ok(value) = std::env::var(name)
                && !value.is_empty()
            {
                private.push(regex::escape(&value));
                private.push(regex::escape(&value.replace('\\', "/")));
            }
        }
        let guard = regex::RegexSetBuilder::new(private)
            .case_insensitive(true)
            .build()?;
        for (name, data) in &verified.sources {
            let text = std::str::from_utf8(data).context("Expected UTF-8 calculator sources")?;
            ensure!(
                !text.contains('\0') && !guard.is_match(text),
                "Private path, credential or binary data in calculator source {name}"
            );
        }
        let engine = verified.revision;
        let result = Self {
            application,
            engine,
            files,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn decode(bytes: &[u8], key: &VerifyingKey) -> Result<Self> {
        ensure!(
            (73..=MAX_INDEX).contains(&bytes.len()) && bytes.starts_with(MAGIC),
            "Invalid release manifest"
        );
        let (message, signature) = bytes.split_at(bytes.len() - 64);
        key.verify_strict(message, &Signature::from_slice(signature)?)
            .context("Release signature could not be verified")?;
        let manifest: Self = serde_json::from_slice(&message[MAGIC.len()..])
            .context("Incompatible release manifest")?;
        manifest.validate()?;
        Ok(manifest)
    }
}

pub fn authority() -> Result<VerifyingKey> {
    let key = option_env!("POB2_RELEASE_PUBLIC_KEY")
        .context("No application release key in this build. Use a signed engine pack.")?;
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(key, &mut bytes).context("Invalid release trust anchor")?;
    let key = VerifyingKey::from_bytes(&bytes)?;
    ensure!(
        key != pack::trust_anchor()? && !key.is_weak(),
        "Application releases need a separate verification key"
    );
    Ok(key)
}
