use super::*;
mod v2;
use qoredb_goals::registry::{Proposal, Source, lookup, register};
use std::{
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

fn hash(ch: char) -> String {
    ch.to_string().repeat(64)
}

fn proposal(revision: &str, version: &str, tag: char) -> Proposal {
    let digits = match tag {
        'a' => ['1', '2', '3', '4'],
        'b' => ['5', '6', '7', '8'],
        _ => ['9', 'a', 'b', 'c'],
    };
    let [tree, lock, manifest, verification] = digits.map(hash);
    Proposal {
        name: "qoredb-labs".into(),
        source: Source {
            revision: revision.into(),
            version: version.into(),
            tree_sha256: tree,
            lock_sha256: lock,
            manifest_sha256: manifest,
            verification_sha256: verification,
            files: 42,
        },
    }
}

fn example() -> (tempfile::TempDir, String) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("candidate");
    files::begin(&dir).unwrap();
    let binary = vec![42u8; 4096];
    let sha = sha256_hex(&binary);
    let mut data = Files::new();
    data.insert("plan.json".into(), release::DEFAULT.to_vec());
    data.insert(
        "store-report.json".into(),
        check_store::release::fixture(&sha, binary.len()),
    );
    data.insert("qoredb".into(), binary);
    let (performance, reports) = performance::release::bundle_fixture(&sha);
    data.insert("performance-report.json".into(), performance);
    for (name, bytes) in fixed_v1() {
        data.insert(name.into(), bytes.to_vec());
    }
    for (rel, name) in paths() {
        data.insert(name, reports[&rel].clone());
    }
    let (raw, report) = manifest(&data, &"a".repeat(40)).unwrap();
    for (name, bytes) in data {
        files::store(&dir, &name, &bytes).unwrap();
    }
    files::store(&dir, MANIFEST, &raw).unwrap();
    files::finish(&dir).unwrap();
    (root, report.candidate.manifest_sha256)
}

struct V2Fixture {
    root: tempfile::TempDir,
    dir: PathBuf,
    registry: PathBuf,
    source_pin: String,
    pin: String,
    binary: PathBuf,
}

impl V2Fixture {
    fn external(&self) -> External<'_> {
        External {
            bin: Some(self.binary.to_str().unwrap()),
            registry: Some(&self.registry),
        }
    }
}

fn build_v2(root: tempfile::TempDir, binary: Vec<u8>) -> V2Fixture {
    let binary_path = root.path().join("external-qoredb");
    fs::write(&binary_path, &binary).unwrap();
    fs::set_permissions(&binary_path, fs::Permissions::from_mode(0o755)).unwrap();
    let sha = sha256_hex(&binary);
    let revision = "a".repeat(40);
    let registry = root.path().join("registry");
    let source_pin = register(
        &registry,
        "empty",
        proposal(&revision, env!("CARGO_PKG_VERSION"), 'a'),
    )
    .unwrap();
    let registered = lookup(&registry, &source_pin).unwrap();
    let mut data = Files::new();
    data.insert("plan.json".into(), release::DEFAULT.to_vec());
    data.insert(
        "store-report.json".into(),
        check_store::release::fixture(&sha, binary.len()),
    );
    let (performance, reports) = performance::release::bundle_fixture(&sha);
    data.insert("performance-report.json".into(), performance);
    for (name, bytes) in fixed_v2() {
        data.insert(name.into(), bytes.to_vec());
    }
    for (rel, name) in paths() {
        data.insert(name, reports[&rel].clone());
    }
    let (raw, report) = manifest_v2(
        &data,
        &revision,
        &source_pin,
        &registered,
        &sha,
        binary.len() as u64,
    )
    .unwrap();
    let dir = root.path().join("candidate");
    files::begin(&dir).unwrap();
    for (name, bytes) in data {
        files::store(&dir, &name, &bytes).unwrap();
    }
    files::store(&dir, MANIFEST, &raw).unwrap();
    files::finish(&dir).unwrap();
    V2Fixture {
        root,
        dir,
        registry,
        source_pin,
        pin: report.candidate.manifest_sha256,
        binary: binary_path,
    }
}

fn example_v2() -> V2Fixture {
    let root = tempfile::tempdir().unwrap();
    build_v2(root, vec![42u8; 4096])
}

fn rewrite_manifest(dir: &Path, mutate: impl FnOnce(&mut Value)) -> String {
    let path = dir.join(MANIFEST);
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    mutate(&mut value);
    let raw = serde_json::to_vec_pretty(&value).unwrap();
    fs::remove_file(&path).unwrap();
    files::store(dir, MANIFEST, &raw).unwrap();
    files::finish(dir).unwrap();
    sha256_hex(&raw)
}

fn restore_manifest(dir: &Path, raw: &[u8]) {
    let path = dir.join(MANIFEST);
    fs::remove_file(&path).unwrap();
    files::store(dir, MANIFEST, raw).unwrap();
    files::finish(dir).unwrap();
}

#[test]
fn movable_packet_replays_offline_without_executing_the_candidate() {
    let (root, pin) = example();
    let dir = root.path().join("moved");
    fs::rename(root.path().join("candidate"), &dir).unwrap();
    let packet = verify(&dir, &pin, External::default()).unwrap();
    assert_eq!(packet.candidate.manifest_sha256, pin);
    assert!(packet.candidate.store_passed && packet.candidate.performance_passed);
    assert_eq!(packet.performance["pairs"], 18);
    assert_eq!(packet.store["checks"], 231);
    assert!(files::begin(&dir).is_err());
    assert!(files::store(&dir, "qoredb", b"other").is_err());
    assert!(verify(&dir, &"0".repeat(64), External::default()).is_err());
    assert!(
        verify(
            &dir,
            &pin,
            External {
                bin: Some("unused/bin"),
                registry: Some(root.path()),
            },
        )
        .is_err()
    );
    let mut fake: Value = serde_json::from_slice(&fs::read(dir.join(MANIFEST)).unwrap()).unwrap();
    fake["production_approved"] = json!(true);
    let raw = serde_json::to_vec_pretty(&fake).unwrap();
    fs::remove_file(dir.join(MANIFEST)).unwrap();
    files::store(&dir, MANIFEST, &raw).unwrap();
    assert!(verify(&dir, &sha256_hex(&raw), External::default()).is_err());
}

#[test]
fn no_unlisted_missing_modified_linked_or_writable_members() {
    let (root, pin) = example();
    let dir = root.path().join("candidate");
    let extra = dir.join("unlisted");
    fs::write(&extra, b"x").unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
    fs::remove_file(extra).unwrap();
    let bench = dir.join("bench-01-r01-candidate.json");
    let outside = root.path().join("untrusted");
    fs::rename(&bench, &outside).unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
    symlink(&outside, &bench).unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
    fs::remove_file(&bench).unwrap();
    fs::hard_link(&outside, &bench).unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
    fs::remove_file(&outside).unwrap();
    fs::set_permissions(&bench, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
    fs::write(&bench, b"changed").unwrap();
    fs::set_permissions(&bench, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(verify(&dir, &pin, External::default()).is_err());
}

#[test]
fn require_full_revision_and_no_traversal() {
    for bad in [
        "",
        ".",
        "main",
        "@-",
        "abcd",
        &"0".repeat(40),
        &"A".repeat(40),
    ] {
        assert!(revision(bad).is_err());
    }
    assert_eq!(paths().len(), 36);
    assert!(paths().values().all(|name| !name.contains('/')));
}

fn write_report_inputs(root: &Path, binary: &[u8]) -> (String, PathBuf, PathBuf) {
    let sha = sha256_hex(binary);
    let store = root.join("store-report.json");
    fs::write(&store, check_store::release::fixture(&sha, binary.len())).unwrap();
    let performance_dir = root.join("performance");
    fs::create_dir(&performance_dir).unwrap();
    let (report, reports) = performance::release::bundle_fixture(&sha);
    fs::write(performance_dir.join("performance-report.json"), report).unwrap();
    for (relative, _) in paths() {
        let path = performance_dir.join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &reports[&relative]).unwrap();
    }
    (sha, store, performance_dir)
}

fn version_script(version: &str) -> Vec<u8> {
    let mut bytes = format!("#!/bin/sh\necho qoredb {version}\n").into_bytes();
    bytes.resize(4096, b'#');
    bytes
}

fn stage_cli(flags: BTreeMap<String, String>) -> Cli {
    Cli {
        command: "stage-release".into(),
        flags,
        json: true,
    }
}
