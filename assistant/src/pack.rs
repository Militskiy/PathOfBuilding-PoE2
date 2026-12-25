//! POB2PK01 is an authenticated manifest followed by independent zlib members.
//! There is no filesystem extraction step. Lua only sees verified source in memory.
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use flate2::bufread::ZlibDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Instant,
};
use tempfile::NamedTempFile;

pub const MAGIC: &[u8; 8] = b"POB2PK01";
pub const BRIDGE: u32 = 1;
pub const PLATFORM: &str = "windows-x86_64";
pub const RUNTIME: &str = "luajit-2.1";
pub const MAX_PACK: usize = 32 * 1024 * 1024;
const MAX_MANIFEST: usize = 2 * 1024 * 1024;
const MAX_FILE: usize = 12 * 1024 * 1024;
const MAX_TOTAL: usize = 128 * 1024 * 1024;
const REQUIRED: &[&str] = &[
    "LICENSE.md",
    "bridge.lua",
    "src/GameVersions.lua",
    "src/HeadlessWrapper.lua",
    "src/Launch.lua",
    "src/Modules/Build.lua",
    "src/Modules/Calcs.lua",
    "src/Classes/ImportTab.lua",
    "runtime/lua/xml.lua",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub length: usize,
    pub compressed: usize,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub version: String,
    pub source: String,
    pub fork: String,
    pub upstream: String,
    pub tree: String,
    pub adapter: String,
    pub bridge: u32,
    pub host_major: u32,
    pub runtime: String,
    pub platform: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub revision: Revision,
    pub entries: Vec<Entry>,
    pub payload_sha256: String,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct LoadTime {
    pub verify_ms: f64,
    pub extract_ms: f64,
    pub initialize_ms: f64,
}

pub struct Verified {
    pub(crate) sources: BTreeMap<String, Vec<u8>>,
    pub revision: Revision,
    pub digest: String,
    pub times: LoadTime,
}

pub fn digest(data: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(data.as_ref()))
}

pub fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn trust_anchor() -> Result<VerifyingKey> {
    let key =
        option_env!("POB2_ENGINE_PUBLIC_KEY").context("No trusted engine key in this build")?;
    let mut bytes = [0u8; 32];
    hex::decode_to_slice(key, &mut bytes).context("Invalid engine trust anchor")?;
    Ok(VerifyingKey::from_bytes(&bytes)?)
}

pub fn allowed(path: &str) -> bool {
    if path == "LICENSE.md" || path == "bridge.lua" {
        return true;
    }
    if path.len() > 224
        || !path.ends_with(".lua")
        || path.split('/').any(|p| {
            let stem = p
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            p.is_empty()
                || p.starts_with('.')
                || p.ends_with(['.', ' '])
                || !p
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_. -".contains(&c))
                || matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX")
                || (stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
        })
    {
        return false;
    }
    match path {
        "src/Classes/PoEAPI.lua"
        | "runtime/lua/socket.lua"
        | "runtime/lua/debugger.lua"
        | "runtime/lua/base64.lua" => false,
        "src/GameVersions.lua"
        | "src/HeadlessWrapper.lua"
        | "src/Launch.lua"
        | "src/_SimpleGraphic.def.lua" => true,
        _ => [
            "src/Classes/",
            "src/Data/",
            "src/Modules/",
            "src/TreeData/",
            "runtime/lua/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix)),
    }
}

impl Revision {
    pub fn check_compatibility(&self) -> Result<()> {
        ensure!(
            self.bridge == BRIDGE
                && self.host_major == env!("CARGO_PKG_VERSION_MAJOR").parse::<u32>()?
                && self.platform == PLATFORM
                && self.runtime == RUNTIME,
            "Incompatible engine. This pack requires host {}, bridge {}, {} on {}. This application uses host {}, bridge {}, {} on {}. Install a compatible application update.",
            self.host_major,
            self.bridge,
            self.runtime,
            self.platform,
            env!("CARGO_PKG_VERSION_MAJOR"),
            BRIDGE,
            RUNTIME,
            PLATFORM
        );
        Ok(())
    }
    pub fn check_identity(&self) -> Result<()> {
        ensure!(
            [&self.source, &self.fork, &self.upstream]
                .iter()
                .all(|v| is_hex(v, 40))
                && is_hex(&self.adapter, 64),
            "Invalid source revision"
        );
        for field in [&self.platform, &self.runtime] {
            ensure!(
                !field.is_empty()
                    && field.len() <= 64
                    && field
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c)),
                "Invalid platform or runtime"
            );
        }
        ensure!(
            !self.version.is_empty()
                && self.version.len() <= 64
                && self
                    .version
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c)),
            "Invalid version"
        );
        ensure!(
            !self.tree.is_empty()
                && self.tree.len() <= 32
                && self.tree.bytes().all(|c| c.is_ascii_digit() || c == b'_'),
            "Invalid tree"
        );
        Ok(())
    }
}
impl Manifest {
    pub fn validate(&self) -> Result<()> {
        let r = &self.revision;
        r.check_identity()?;
        r.check_compatibility()?;
        ensure!(self.entries.len() <= 5000, "Too many sources");
        let mut seen = HashSet::new();
        let mut total = 0usize;
        let mut previous = "";
        for entry in &self.entries {
            let name = entry.path.as_str();
            ensure!(
                name > previous && allowed(name) && seen.insert(name.to_ascii_lowercase()),
                "Unsafe, duplicated or unsorted source"
            );
            previous = name;
            ensure!(
                entry.length <= MAX_FILE
                    && entry.compressed > 0
                    && entry.compressed <= MAX_PACK
                    && is_hex(&entry.sha256, 64),
                "Invalid source metadata"
            );
            total += entry.length;
            ensure!(total <= MAX_TOTAL, "Unpacked engine too large");
            if name == "bridge.lua" {
                ensure!(entry.sha256 == r.adapter, "Adapter pin mismatch");
            }
        }
        for name in REQUIRED {
            ensure!(
                self.entries.iter().any(|e| e.path == *name),
                "Engine missing {name}"
            );
        }
        ensure!(
            self.entries
                .iter()
                .any(|e| e.path == format!("src/TreeData/{}/tree.lua", r.tree)),
            "Missing selected tree"
        );
        Ok(())
    }
}

pub fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let ty = fs::symlink_metadata(path)?.file_type();
    ensure!(ty.is_file() && !ty.is_symlink(), "Expected a regular file");
    let mut buf = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)?;
    ensure!(buf.len() <= limit, "Input exceeds size limit");
    Ok(buf)
}

pub fn verify(bytes: &[u8], key: &VerifyingKey) -> Result<Verified> {
    let start = Instant::now();
    ensure!(
        (76..=MAX_PACK).contains(&bytes.len()) && bytes.starts_with(MAGIC),
        "Invalid engine archive"
    );
    let size = u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
    ensure!(
        size <= MAX_MANIFEST && 76 + size < bytes.len(),
        "Invalid engine manifest length"
    );
    let sig = Signature::from_slice(&bytes[12..76])?;
    let (manifest, payload) = bytes[76..].split_at(size);
    key.verify_strict(manifest, &sig)
        .context("Untrusted engine signature")?;
    let manifest: Manifest = serde_json::from_slice(manifest)?;
    manifest.validate()?;
    ensure!(
        digest(payload) == manifest.payload_sha256,
        "Altered engine payload"
    );
    let hash = digest(bytes);
    let verify_ms = millis(start);
    let start = Instant::now();
    let mut sources = BTreeMap::new();
    let mut rest = payload;
    for entry in manifest.entries {
        ensure!(rest.len() >= entry.compressed, "Truncated engine archive");
        let (part, next) = rest.split_at(entry.compressed);
        rest = next;
        let mut data = Vec::with_capacity(entry.length);
        let mut decoder = ZlibDecoder::new(part);
        (&mut decoder)
            .take(entry.length as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(
            decoder.total_in() == entry.compressed as u64
                && data.len() == entry.length
                && digest(&data) == entry.sha256,
            "Source verification failed"
        );
        if data.starts_with(b"\x1b") {
            bail!("Compiled Lua is forbidden");
        }
        sources.insert(entry.path, data);
    }
    ensure!(rest.is_empty(), "Unexpected data in archive");
    Ok(Verified {
        sources,
        revision: manifest.revision,
        digest: hash,
        times: LoadTime {
            verify_ms,
            extract_ms: millis(start),
            initialize_ms: 0.,
        },
    })
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let mut out = NamedTempFile::new_in(dir)?;
    out.write_all(bytes)?;
    out.as_file().sync_all()?;
    out.persist(path)?;
    Ok(())
}

pub fn millis(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_sources_to_portable_code_and_data() {
        for p in [
            "src/../file.lua",
            "src/Classes/D:.lua",
            "/src/Data/foo.lua",
            "src/Data/COM1.lua",
            "src/Data/NUL .lua",
            "src/Data/.hidden.lua",
            "src\\Data\\bad.lua",
            "runtime/lua/socket.lua",
            "src/Classes/PoEAPI.lua",
            "src/UpdateApply.lua",
            "src/Data/f.exe",
            "src/Modules/link//ok.lua",
            "src/Data/f.lua:ads",
            "src/Data/a.lua.",
        ] {
            assert!(!allowed(p), "{p}");
        }
        for p in [
            "src/Data/Sub/file.lua",
            "runtime/lua/sha1/common.lua",
            "bridge.lua",
            "src/HeadlessWrapper.lua",
        ] {
            assert!(allowed(p));
        }
    }
}
