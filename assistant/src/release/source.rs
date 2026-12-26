use super::manifest::{self, Artifact, INDEX, MAX_INDEX, Manifest};
use crate::{
    engine::update::VerifiedPack,
    pack::{MAX_PACK, read_bounded},
};
use anyhow::{Context, Result, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) enum Signed {
    Pack(Box<VerifiedPack>),
    Inventory(Vec<u8>),
}
impl Signed {
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Pack(pack) => pack.bytes(),
            Self::Inventory(bytes) => bytes,
        }
    }
}

pub(super) enum Source {
    Directory(PathBuf),
    Pack(PathBuf),
    Site(Client, Url),
}

impl Source {
    pub fn from_input(root: &Path, input: Option<&Path>) -> Result<Option<Self>> {
        if let Some(path) = input {
            let metadata = std::fs::symlink_metadata(path)
                .context("Choose a local signed release folder or pack")?;
            super::regular(&metadata)?;
            if metadata.is_file() {
                ensure!(
                    path.extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("pack")),
                    "Choose a .pack file or its release directory"
                );
                return Ok(Some(Self::Pack(path.into())));
            }
            ensure!(metadata.is_dir(), "Choose a regular folder");
            return Ok(Some(Self::Directory(path.into())));
        }
        if let Some(config) = option_env!("POB2_RELEASE_ORIGIN").filter(|s| !s.is_empty()) {
            let base = site(config)?;
            let client = Client::builder()
                .https_only(true)
                .redirect(Policy::none())
                .timeout(Duration::from_secs(90))
                .connect_timeout(Duration::from_secs(8))
                .user_agent(concat!("PoE2-Optimizer/", env!("CARGO_PKG_VERSION")))
                .build()
                .context("Could not prepare the release connection")?;
            return Ok(Some(Self::Site(client, base)));
        }
        // An offline build never contacts the network for releases.
        let input = root.join("updates");
        if input.join(INDEX).try_exists()? {
            Self::from_input(root, Some(&input))
        } else {
            Ok(None)
        }
    }

    fn fetch(&self, name: &str, limit: usize) -> Result<Vec<u8>> {
        ensure!(
            name == INDEX || manifest::FILES.iter().any(|f| f.0 == name),
            "Unexpected release filename"
        );
        match self {
            Self::Directory(dir) => {
                let path = dir.join(name);
                super::regular(&std::fs::symlink_metadata(&path).context("Release file missing")?)?;
                read_bounded(&path, limit)
            }
            Self::Pack(path) => read_bounded(path, limit),
            Self::Site(client, base) => {
                let url = base.join(name)?;
                let response = client.get(url).send().map_err(|_| {
                    anyhow::anyhow!("The release site is unavailable. Try again later.")
                })?;
                ensure!(
                    response.status() == 200,
                    "No update was downloaded (HTTP {}).",
                    response.status().as_u16()
                );
                ensure!(
                    response.content_length().is_none_or(|n| n <= limit as u64),
                    "Oversized release file"
                );
                let mut bytes = Vec::new();
                response
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)
                    .context("Incomplete download")?;
                ensure!(bytes.len() <= limit, "Oversized release response");
                Ok(bytes)
            }
        }
    }

    pub fn index(&self) -> Result<(Manifest, Signed)> {
        if let Self::Pack(path) = self {
            // Signed standalone packs can also reach the desktop on removable media.
            let bytes = read_bounded(path, MAX_PACK)?;
            let pack = VerifiedPack::from_bytes(bytes)?;
            let artifact = Artifact {
                name: manifest::BASELINE.into(),
                size: pack.bytes().len(),
                sha256: pack.hash.clone(),
            };
            return Ok((
                Manifest {
                    application: None,
                    engine: pack.revision.clone(),
                    files: vec![artifact],
                },
                Signed::Pack(Box::new(pack)),
            ));
        }
        let bytes = self.fetch(INDEX, MAX_INDEX)?;
        Ok((
            Manifest::decode(&bytes, &manifest::authority()?)?,
            Signed::Inventory(bytes),
        ))
    }

    pub fn artifact(&self, file: &Artifact) -> Result<Vec<u8>> {
        let data = self.fetch(&file.name, file.size)?;
        file.verify(&data)?;
        Ok(data)
    }
}

fn site(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|_| anyhow::anyhow!("Invalid release site"))?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path().ends_with('/'),
        "Use a fixed HTTPS release directory without credentials"
    );
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_url_never_accepts_credentials_or_a_masked_location() {
        for value in [
            "file:///tmp/",
            "http://host/releases/",
            "https://name:pw@host/",
            "https://good/dir/?q=x",
            "https://good/#x",
            "https://good/dir",
        ] {
            assert!(site(value).is_err());
        }
        let origin = site("https://example.org/stable/").unwrap();
        assert_eq!(
            origin.join(INDEX).unwrap().as_str(),
            "https://example.org/stable/release.p2"
        );
    }
}
