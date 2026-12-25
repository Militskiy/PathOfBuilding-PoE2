use ed25519_dalek::{Signer, SigningKey};
use flate2::{Compression, write::ZlibEncoder};
use pob2_optimizer::{engine::update::Installation, pack::*};
use rand_core::OsRng;
use std::{fs, io::Write};

fn sample() -> (Manifest, Vec<u8>) {
    let source = b"return {}";
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(source).unwrap();
    let data = encoder.finish().unwrap();
    let mut payload = Vec::new();
    let mut entries: Vec<_> = [
        "LICENSE.md",
        "bridge.lua",
        "runtime/lua/xml.lua",
        "src/Classes/ImportTab.lua",
        "src/GameVersions.lua",
        "src/HeadlessWrapper.lua",
        "src/Launch.lua",
        "src/Modules/Build.lua",
        "src/Modules/Calcs.lua",
        "src/TreeData/1_0/tree.lua",
    ]
    .into_iter()
    .map(|name| {
        payload.extend_from_slice(&data);
        Entry {
            path: name.to_string(),
            length: source.len(),
            compressed: data.len(),
            sha256: digest(source),
        }
    })
    .collect();
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let revision = Revision {
        version: "test".into(),
        source: "a".repeat(40),
        fork: "b".repeat(40),
        upstream: "c".repeat(40),
        tree: "1_0".into(),
        adapter: digest(source),
        bridge: BRIDGE,
        host_major: 0,
        runtime: RUNTIME.into(),
        platform: PLATFORM.into(),
    };
    (
        Manifest {
            revision,
            entries,
            payload_sha256: digest(&payload),
        },
        payload,
    )
}
fn sign(key: &SigningKey, m: &Manifest, body: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(m).unwrap();
    let mut result = MAGIC.to_vec();
    result.extend((json.len() as u32).to_le_bytes());
    result.extend(key.sign(&json).to_bytes());
    result.extend(json);
    result.extend(body);
    result
}
#[test]
fn signed_round_trip_wrong_authority_and_tampering() {
    let key = SigningKey::generate(&mut OsRng);
    let (manifest, body) = sample();
    let mut bytes = sign(&key, &manifest, &body);
    assert_eq!(
        verify(&bytes, &key.verifying_key()).unwrap().revision,
        manifest.revision
    );
    assert!(verify(&bytes, &SigningKey::generate(&mut OsRng).verifying_key()).is_err());
    for end in [0, 7, 12, 76, bytes.len() - 1] {
        assert!(verify(&bytes[..end], &key.verifying_key()).is_err())
    }
    *bytes.last_mut().unwrap() ^= 1;
    assert!(verify(&bytes, &key.verifying_key()).is_err());
}
#[test]
fn valid_signature_does_not_override_source_integrity_or_contract() {
    let key = SigningKey::generate(&mut OsRng);
    let (manifest, body) = sample();
    let changes: [fn(&mut Manifest); 9] = [
        |m| m.revision.bridge += 1,
        |m| m.revision.host_major += 1,
        |m| m.revision.runtime = "puc-lua".into(),
        |m| m.entries[0].sha256 = digest(b"altered"),
        |m| m.entries[0].length += 1,
        |m| m.entries[0].length = usize::MAX,
        |m| m.entries[0].compressed += 1,
        |m| m.entries[0].path = "../bad.lua".into(),
        |m| m.entries.push(m.entries.last().unwrap().clone()),
    ];
    for change in changes {
        let mut m = manifest.clone();
        change(&mut m);
        assert!(verify(&sign(&key, &m, &body), &key.verifying_key()).is_err());
    }
}
#[test]
fn case_insensitive_duplicates_are_rejected() {
    let (mut m, _) = sample();
    let mut other = m.entries.last().unwrap().clone();
    other.path = "src/TreeData/1_0/TREE.lua".into();
    m.entries.push(other);
    m.entries.sort_by(|a, b| a.path.cmp(&b.path));
    assert!(m.validate().is_err());
}
#[test]
fn interrupted_writes_and_bad_selection_cannot_choose_arbitrary_files() {
    let temp = tempfile::tempdir().unwrap();
    let app = Installation {
        baseline: temp.path().join("baseline.pack"),
        directory: temp.path().join("engines"),
    };
    let path = app.directory.join("selection.json");
    let old = app.selection().unwrap();
    atomic_write(&path, &serde_json::to_vec(&old).unwrap()).unwrap();
    let mut tmp = tempfile::NamedTempFile::new_in(&app.directory).unwrap();
    tmp.write_all(br#"{"active":"other"#).unwrap();
    tmp.as_file().sync_all().unwrap();
    drop(tmp);
    assert_eq!(app.selection().unwrap(), old);
    fs::write(path, br#"{"active":"../bad.pack","previous":null}"#).unwrap();
    assert!(app.selection().is_err());
}
#[test]
fn update_preview_must_match_install() {
    let temp = tempfile::tempdir().unwrap();
    let app = Installation::new(temp.path()).unwrap();
    let pack = temp.path().join("preview.pack");
    fs::write(&pack, b"different revision").unwrap();
    let old = app.selection().unwrap();
    let error = app
        .install(&pack, Some(&"0".repeat(64)))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("preview"));
    assert_eq!(app.selection().unwrap(), old);
}
