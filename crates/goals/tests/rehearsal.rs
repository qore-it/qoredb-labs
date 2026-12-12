use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use qoredb_goals::archive::ObservationRun;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::{Archive, TaskKey};
use serde_json::{Value, json};

fn write(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

struct Packet {
    _temp: tempfile::TempDir,
    dir: PathBuf,
    archive: PathBuf,
}

impl Packet {
    fn new(approved_shape: bool) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("evidence");
        fs::create_dir(&dir).unwrap();
        let checks = json!([
            {"name": "manifest_pinned", "ok": true},
            {"name": "manifest_unchanged", "ok": true},
            {"name": "chunk_hashes_verified", "ok": true},
            {"name": "source_unchanged", "ok": true},
            {"name": "canonical_feed_agrees", "ok": true},
            {"name": "restored_authority_identity", "ok": true},
            {"name": "verify_store_matches", "ok": true},
            {"name": "restore_report_matches", "ok": true},
            {"name": "guard_cursor_present", "ok": true},
            {"name": "guard_verify_reads_bytes", "ok": true},
            {"name": "deadline", "ok": true},
        ]);
        let store_id = [7; 16];
        let store =
            json!({"store_id": store_id, "head": 16, "events": 22, "logical_payload_bytes": 237});
        let manifest = "a".repeat(64);
        let package = "b".repeat(64);
        let feed = "c".repeat(64);
        let kind = if approved_shape {
            "approved"
        } else {
            "synthetic"
        };
        let auth = if approved_shape {
            "synthetic-approved-shape"
        } else {
            "synthetic-only"
        };
        let summary = json!({
            "command": "import-rehearsal", "verdict": "pass",
            "profile": {"kind": kind, "synthetic_only": true, "authorization_kind": auth,
                        "path": "/operator-private/profile.json"},
            "source": {"kind": kind, "synthetic_shape": true, "total_input_bytes": 2710,
                       "manifest_sha256": manifest, "dir": "/operator-private/export",
                       "pinned_manifest_sha256": approved_shape.then_some(&manifest)},
            "limits": {"deadline_sec": 10},
            "expected": {"transactions": 16, "events": 22},
            "expected_logical_payload_bytes": 237,
            "import": {"limit": 8, "start": {"committed": 8, "verdict": "in_progress"},
                       "resume": {"committed": 8, "replayed": 0, "verdict": "complete"}},
            "store": store, "restore": store,
            "backup": {"sha256": package, "verify_sha256": package, "physical_bytes": 4096},
            "canonical_feed_sha256": {"expected": feed, "live": feed, "restored": feed},
            "sizes": {"store": {"allocated": 2048}, "restore": {"allocated": 4096}},
            "total_ms": 8.1,
            "checks": checks, "checks_passed": 11, "checks_total": 11
        });
        write(&dir.join("summary.json"), &summary);
        write(&dir.join("checks.json"), &checks);
        let receipt = json!({"sha256": package, "physical_bytes": 4096, "store": store});
        for name in ["backup.json", "verify.json", "restore.json"] {
            write(&dir.join(name), &receipt);
        }
        Self {
            archive: temp.path().join("archive"),
            _temp: temp,
            dir,
        }
    }

    fn record(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .arg("record-rehearsal")
            .arg("--evidence-dir")
            .arg(&self.dir)
            .arg("--archive")
            .arg(&self.archive)
            .arg("--json")
            .output()
            .unwrap()
    }

    fn observation(&self, code: i32) -> ObservationRun {
        let output = self.record();
        assert_eq!(
            output.status.code(),
            Some(code),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("/operator-private"));
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn approved_shaped_fixture_is_archived_once_as_non_qualifying_observation() {
    let packet = Packet::new(true);
    let run = packet.observation(0);
    assert_eq!(run, packet.observation(0));
    assert!(run.observation.blockers.is_empty());
    assert_eq!(
        run.observation.details["source_class"],
        "synthetic_approved_shape"
    );
    assert_eq!(run.observation.details["qualification_evidence"], false);
    assert_eq!(
        run.observation.details["product_gate"],
        "qoredb.multi-pb.v1"
    );
    assert_eq!(
        run.observation.details["product_floor_logical_bytes"],
        2_000_000_000_000_000_u64
    );
    assert_eq!(
        run.observation.details["reported"]["retained_logical_payload_bytes"],
        237
    );
    assert_eq!(run.observation.artifacts_sha256.len(), 5);
    assert_eq!(
        run.observation.artifacts_sha256["summary.json"],
        sha256_hex(&fs::read(packet.dir.join("summary.json")).unwrap())
    );

    let task = TaskKey::new("import-rehearsal", "evidence-admission");
    let archive = Archive::open(&packet.archive).unwrap();
    assert_eq!(archive.entries().unwrap().len(), 1);
    assert!(archive.champion(&task).unwrap().is_none());
    assert!(archive.context(&task).unwrap().known_runs.is_empty());
    drop(archive);

    let output = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(["history", "--archive"])
        .arg(&packet.archive)
        .args(["--task", "import-rehearsal", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let history: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(history[0]["run_id"], run.run_id);
    assert_eq!(history[0]["status"], "checked");
    assert!(history[0]["promoted"].is_null());
}

#[test]
fn missing_and_stale_restore_receipts_are_blocked_and_kept() {
    let packet = Packet::new(false);
    let restore = packet.dir.join("restore.json");
    let valid = fs::read(&restore).unwrap();
    fs::remove_file(&restore).unwrap();
    let missing = packet.observation(3);
    assert_eq!(missing.observation.blockers, ["missing:restore.json"]);

    let mut stale: Value = serde_json::from_slice(&valid).unwrap();
    stale["store"]["store_id"][0] = json!(8);
    write(&restore, &stale);
    let mismatch = packet.observation(3);
    assert_eq!(mismatch.observation.blockers, ["mismatch:restore.json"]);

    fs::write(restore, valid).unwrap();
    let checked = packet.observation(0);
    let archive = Archive::open(&packet.archive).unwrap();
    assert_eq!(archive.entries().unwrap().len(), 3);
    assert_eq!(missing.sequence, 1);
    assert_eq!(mismatch.sequence, 2);
    assert_eq!(checked.sequence, 3);
}

#[test]
fn pass_and_perfect_counts_cannot_replace_a_required_check() {
    let packet = Packet::new(false);
    let path = packet.dir.join("summary.json");
    let mut summary: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    summary["checks"][5]["name"] = json!("unrelated_check");
    write(&path, &summary);
    write(&packet.dir.join("checks.json"), &summary["checks"]);
    let blocked = packet.observation(3);
    assert_eq!(
        blocked.observation.blockers,
        ["missing_or_failed_required_checks"]
    );
}

#[test]
fn inconsistent_source_claim_is_blocked_and_symlink_is_not_read() {
    let packet = Packet::new(true);
    let path = packet.dir.join("summary.json");
    let mut summary: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    summary["profile"]["synthetic_only"] = json!(false);
    write(&path, &summary);
    let verify = packet.dir.join("verify.json");
    fs::remove_file(&verify).unwrap();
    std::os::unix::fs::symlink(packet.dir.join("backup.json"), verify).unwrap();
    let blocked = packet.observation(3);
    assert_eq!(
        blocked.observation.blockers,
        ["inconsistent_source_declarations", "invalid:verify.json"]
    );
    assert!(
        !blocked
            .observation
            .artifacts_sha256
            .contains_key("verify.json")
    );
}

#[test]
fn missing_summary_does_not_create_archive() {
    let packet = Packet::new(false);
    fs::remove_file(packet.dir.join("summary.json")).unwrap();
    let missing = packet.record();
    assert_eq!(missing.status.code(), Some(1));
    assert!(!packet.archive.exists());
}

#[test]
fn archive_detects_an_edited_observation_on_reopen() {
    let packet = Packet::new(false);
    let run = packet.observation(0);
    let path = packet
        .archive
        .join("runs")
        .join(format!("000001-{}.json", run.run_id));
    let mut entry: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    entry["observation"]["details"]["qualification_evidence"] = json!(true);
    write(&path, &entry);
    let error = Archive::open(&packet.archive).expect_err("edited observation must be refused");
    assert!(error.to_string().contains("observation contents"));
    assert!(path.is_file(), "a bad record is preserved for inspection");
}
