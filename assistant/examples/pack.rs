//! Pack builder for maintainers. Only the public key is compiled into the player application.
use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signer, SigningKey};
use flate2::{Compression, write::ZlibEncoder};
use pob2_optimizer::pack::*;
use rand_core::OsRng;
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};
use walkdir::WalkDir;

// Also guard direct invocations of the maintainer executable. The wrapper
// cannot check a newly created key path before the operator runs keygen.
fn outside_checkout(dir: &Path) -> Result<()> {
    let path = dir.canonicalize()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("Missing repository root")?
        .canonicalize()?;
    ensure!(
        !path.starts_with(root) && !path.ancestors().any(|p| p.join(".git").exists()),
        "Keep signing keys outside the repository"
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    if args.len() == 2 && args[0] == Path::new("keygen") {
        let dir = std::path::absolute(&args[1])?;
        outside_checkout(dir.parent().context("Choose a fresh key directory")?)?;
        fs::create_dir(&dir)
            .context("Choose a fresh development key directory outside the checkout")?;
        let key = SigningKey::generate(&mut OsRng);
        atomic_write(&dir.join("secret.key"), &key.to_bytes())?;
        atomic_write(
            &dir.join("public.hex"),
            hex::encode(key.verifying_key().to_bytes()).as_bytes(),
        )?;
        return Ok(());
    }
    let [
        source,
        version,
        commit,
        fork,
        upstream,
        bridge,
        keys,
        output,
        cache,
    ] = args.as_slice()
    else {
        anyhow::bail!("pack SOURCE VERSION COMMIT FORK UPSTREAM BRIDGE KEYS OUTPUT CACHE")
    };
    let start = Instant::now();
    outside_checkout(keys)?;
    let target = std::path::absolute(output)?;
    let parent = target.parent().context("Choose a pack filename")?;
    let key_root = keys.canonicalize()?;
    ensure!(
        !parent
            .ancestors()
            .find(|p| p.exists())
            .context("Missing destination")?
            .canonicalize()?
            .starts_with(key_root),
        "Never write an engine pack in the signing directory"
    );
    let key = SigningKey::from_bytes(
        read_bounded(&keys.join("secret.key"), 32)?
            .as_slice()
            .try_into()?,
    );
    ensure!(
        hex::encode(key.verifying_key().to_bytes()).as_bytes()
            == read_bounded(&keys.join("public.hex"), 64)?,
        "Key mismatch"
    );
    let mut files = BTreeMap::new();
    files.insert("LICENSE.md".to_string(), source.join("LICENSE.md"));
    files.insert("bridge.lua".to_string(), bridge.clone());
    for name in ["src", "runtime/lua"] {
        for entry in WalkDir::new(source.join(name)).follow_links(false) {
            let entry = entry?;
            let relative = entry
                .path()
                .strip_prefix(source)?
                .to_str()
                .context("Unsupported name")?
                .replace('\\', "/");
            if allowed(&relative) {
                ensure!(
                    entry.file_type().is_file() && !entry.path_is_symlink(),
                    "Unexpected link in sources"
                );
                ensure!(
                    files.insert(relative, entry.into_path()).is_none(),
                    "Duplicate source"
                );
            }
        }
    }
    let mut payload = Vec::new();
    let mut entries = Vec::new();
    let mut reused = 0;
    let mut tree = String::new();
    let mut adapter = String::new();
    for (path, file) in files {
        let bytes = read_bounded(&file, 12 << 20)?;
        let bytes = if bytes.windows(2).any(|p| p == b"\r\n") {
            bytes
                .iter()
                .enumerate()
                .filter(|(i, b)| **b != b'\r' || bytes.get(*i + 1) != Some(&b'\n'))
                .map(|(_, b)| *b)
                .collect()
        } else {
            bytes
        };
        let sha256 = digest(&bytes);
        if path == "bridge.lua" {
            adapter = sha256.clone();
        }
        if path == "src/GameVersions.lua" {
            // Read the upstream declaration without executing unverified source.
            tree = std::str::from_utf8(&bytes)?
                .lines()
                .find_map(|line| line.strip_prefix("treeVersionList = "))
                .and_then(|list| list.split_once('{'))
                .and_then(|(_, values)| values.split_once('}'))
                .and_then(|(values, _)| values.trim_end_matches([',', ' ']).rsplit(',').next())
                .context("Unknown tree version declaration")?
                .trim()
                .trim_matches('"')
                .to_owned();
        }
        let blob = cache.join(format!("{sha256}.z"));
        let compressed = if let Ok(data) = read_bounded(&blob, MAX_PACK) {
            reused += 1;
            data
        } else {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(6));
            enc.write_all(&bytes)?;
            let data = enc.finish()?;
            atomic_write(&blob, &data)?;
            data
        };
        entries.push(Entry {
            path,
            length: bytes.len(),
            compressed: compressed.len(),
            sha256,
        });
        payload.extend(compressed);
    }
    let revision = Revision {
        version: version.to_string_lossy().to_string(),
        source: commit.to_string_lossy().to_string(),
        fork: fork.to_string_lossy().to_string(),
        upstream: upstream.to_string_lossy().to_string(),
        tree,
        adapter,
        bridge: BRIDGE,
        host_major: env!("CARGO_PKG_VERSION_MAJOR").parse()?,
        runtime: RUNTIME.into(),
        platform: PLATFORM.into(),
    };
    let manifest = Manifest {
        revision,
        entries,
        payload_sha256: digest(&payload),
    };
    manifest.validate()?;
    let encoded = serde_json::to_vec(&manifest)?;
    let signature = key.sign(&encoded);
    key.verifying_key()
        .verify_strict(&encoded, &signature)
        .context("Unable to verify newly generated signature")?;
    let mut bytes = Vec::from(*MAGIC);
    bytes.extend((encoded.len() as u32).to_le_bytes());
    bytes.extend(signature.to_bytes());
    bytes.extend_from_slice(&encoded);
    bytes.extend(payload);
    ensure!(
        bytes[76..76 + encoded.len()] == encoded && bytes[12..76] == signature.to_bytes(),
        "Invalid container"
    );
    let create_ms = millis(start);
    let checked =
        verify(&bytes, &key.verifying_key()).context("Recheck sources and cached blobs")?;
    atomic_write(output, &bytes)?;
    println!(
        "{}",
        serde_json::json!({"version":checked.revision.version,"files":manifest.entries.len(),"length":bytes.len(),"reused":reused,"hash":checked.digest,"create_ms":create_ms,"readback":checked.times})
    );
    Ok(())
}
