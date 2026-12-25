//! Offline maintainer tool. The distribution contains neither signing program.
use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signer, SigningKey};
use pob2_optimizer::{
    pack::{atomic_write, digest, read_bounded},
    release::manifest::{self, Manifest},
};
use std::{
    env,
    path::{Path, PathBuf},
};

fn main() -> Result<()> {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(Into::into).collect();
    let [folder, kind, keys] = args.as_slice() else {
        anyhow::bail!("release DIRECTORY application|engine SIGNING_DIRECTORY")
    };
    let app = match kind.to_str() {
        Some("application") => Some(env!("CARGO_PKG_VERSION").to_string()),
        Some("engine") => None,
        _ => anyhow::bail!("Choose application or engine"),
    };
    let keys = keys.canonicalize()?;
    ensure!(
        !keys.starts_with(folder.canonicalize()?)
            && !keys.starts_with(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .context("Missing repository root")?
                    .canonicalize()?
            ),
        "Keep keys outside both the checkout and package"
    );
    let key = SigningKey::from_bytes(
        read_bounded(&keys.join("secret.key"), 32)?
            .as_slice()
            .try_into()?,
    );
    let public = manifest::authority()?;
    ensure!(key.verifying_key() == public, "Release key mismatch");
    let index = Manifest::inspect(folder, app)?;
    let mut bytes = manifest::MAGIC.to_vec();
    bytes.extend(serde_json::to_vec(&index)?);
    let signature = key.sign(&bytes);
    bytes.extend(signature.to_bytes());
    ensure!(
        Manifest::decode(&bytes, &public)? == index,
        "Release read-back failed"
    );
    atomic_write(&folder.join(manifest::INDEX), &bytes)?;
    println!(
        "{}",
        serde_json::json!({"receipt":digest(&bytes),"release":index})
    );
    Ok(())
}
