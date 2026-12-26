//! Independently signed application releases and untrusted local media.
use ed25519_dalek::{Signer, SigningKey};
use pob2_optimizer::{
    pack::{self, Revision},
    release::manifest::*,
};
use rand_core::OsRng;
use std::path::Path;

fn release() -> Manifest {
    Manifest {
        application: Some("0.1.1".into()),
        engine: Revision {
            version: "0.28.0".into(),
            source: "a".repeat(40),
            fork: "b".repeat(40),
            upstream: "c".repeat(40),
            tree: "1_0".into(),
            adapter: "d".repeat(64),
            bridge: 1,
            host_major: 0,
            platform: pack::PLATFORM.into(),
            runtime: pack::RUNTIME.into(),
        },
        files: FILES
            .iter()
            .map(|(name, _)| Artifact::from_bytes(name, b"trusted"))
            .collect(),
    }
}
fn encode(key: &SigningKey, release: &Manifest) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(serde_json::to_vec(release).unwrap());
    bytes.extend(key.sign(&bytes).to_bytes());
    bytes
}
#[test]
fn no_replay_across_authorities_protocols_or_altered_inventory() {
    let key = SigningKey::generate(&mut OsRng);
    let unrelated = SigningKey::generate(&mut OsRng);
    let r = release();
    let data = encode(&key, &r);
    let parse = |bytes: &[u8]| Manifest::decode(bytes, &key.verifying_key());
    assert_eq!(parse(&data).unwrap(), r);
    assert!(Manifest::decode(&data, &unrelated.verifying_key()).is_err());
    for off in [0, 7, 10, data.len() - 1] {
        let mut bytes = data.clone();
        bytes[off] ^= 1;
        assert!(parse(&bytes).is_err());
        assert!(parse(&data[..off]).is_err());
    }
    let mut changed = r.clone();
    changed.files[1].sha256 = "0".repeat(64);
    assert!(changed.files[1].verify(b"trusted").is_err());
    assert!(r.files[1].verify(b"malware").is_err());
    assert!(parse(&vec![0; MAX_INDEX + 1]).is_err());
}
#[test]
fn even_signed_manifest_cannot_write_arbitrary_paths_or_run_a_second_program() {
    let key = SigningKey::generate(&mut OsRng);
    let invalid: [fn(&mut Manifest); 13] = [
        |r| r.files[1].name = "../setup.exe".into(),
        |r| r.files[1].name = "pob2-optimizer.exe".into(), // Pre-rename launcher.
        |r| r.files[2].name = "Poe2-OPTIMIZER.exe".into(),
        |r| r.files[3].name = "c:\\setup.dll".into(),
        |r| r.files[1].name = "poe2-optimizer.exe:payload".into(),
        |r| r.files[0].size = pack::MAX_PACK + 1,
        |r| r.files[1].size = usize::MAX,
        |r| r.files[4].size = 0,
        |r| r.files[1].sha256 = "x".repeat(64),
        |r| r.files.push(Artifact::from_bytes("loader.dll", b"ignored")),
        |r| r.application = None,
        |r| r.application = Some("1.2.3".into()),
        |r| r.engine.platform = "other".into(),
    ];
    for change in invalid {
        let mut r = release();
        change(&mut r);
        assert!(Manifest::decode(&encode(&key, &r), &key.verifying_key()).is_err());
    }
    let mut r = release();
    r.application = None;
    r.files.truncate(1);
    r.validate().unwrap();
    r.engine.bridge += 1;
    let reason = r.validate().unwrap_err().to_string();
    assert!(
        reason.contains("application update")
            && reason.contains("requires host 0, bridge 2")
            && reason.contains("uses host 0, bridge 1")
            && reason.contains(pack::RUNTIME)
    );
    assert!(version("0.10.0").unwrap() > version("0.2.0").unwrap());
    for name in ["", "1.2", "1.0.0.1", "1.2.x", "1.3.000", "1.3.4#foo"] {
        assert!(version(name).is_err());
    }
}
#[test]
fn calculator_status_keeps_working_with_a_corrupt_local_selection() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    std::fs::create_dir(home.join("engines")).unwrap();
    std::fs::write(
        home.join("engines/selection.json"),
        r#"{"active":"../arbitrary"}"#,
    )
    .unwrap();
    let info = pob2_optimizer::release::status(home).unwrap();
    assert!(info.active.is_none());
    assert!(
        info.warnings
            .iter()
            .any(|w| w.contains("Restore the bundled"))
    );
    assert!(!home.join(Path::new("v1")).exists());
}
