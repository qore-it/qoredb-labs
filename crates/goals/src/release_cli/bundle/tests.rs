use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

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
    for (name, bytes) in fixed() {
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

#[test]
fn movable_packet_replays_offline_without_executing_the_candidate() {
    let (root, pin) = example();
    let dir = root.path().join("moved");
    fs::rename(root.path().join("candidate"), &dir).unwrap();
    let packet = verify(&dir, &pin).unwrap();
    assert_eq!(packet.candidate.manifest_sha256, pin);
    assert!(packet.candidate.store_passed && packet.candidate.performance_passed);
    assert_eq!(packet.performance["pairs"], 18);
    assert_eq!(packet.store["checks"], 231);
    assert!(files::begin(&dir).is_err());
    assert!(files::store(&dir, "qoredb", b"other").is_err());
    assert!(verify(&dir, &"0".repeat(64)).is_err());
    let mut fake: Value = serde_json::from_slice(&fs::read(dir.join(MANIFEST)).unwrap()).unwrap();
    fake["production_approved"] = json!(true);
    let raw = serde_json::to_vec_pretty(&fake).unwrap();
    fs::remove_file(dir.join(MANIFEST)).unwrap();
    files::store(&dir, MANIFEST, &raw).unwrap();
    assert!(verify(&dir, &sha256_hex(&raw)).is_err());
}

#[test]
fn no_unlisted_missing_modified_linked_or_writable_members() {
    let (root, pin) = example();
    let dir = root.path().join("candidate");
    let extra = dir.join("unlisted");
    fs::write(&extra, b"x").unwrap();
    assert!(verify(&dir, &pin).is_err());
    fs::remove_file(extra).unwrap();
    let bench = dir.join("bench-01-r01-candidate.json");
    let outside = root.path().join("untrusted");
    fs::rename(&bench, &outside).unwrap();
    assert!(verify(&dir, &pin).is_err());
    symlink(&outside, &bench).unwrap();
    assert!(verify(&dir, &pin).is_err());
    fs::remove_file(&bench).unwrap();
    fs::hard_link(&outside, &bench).unwrap();
    assert!(verify(&dir, &pin).is_err());
    fs::remove_file(&outside).unwrap();
    fs::set_permissions(&bench, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(verify(&dir, &pin).is_err());
    fs::write(&bench, b"changed").unwrap();
    fs::set_permissions(&bench, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(verify(&dir, &pin).is_err());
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
