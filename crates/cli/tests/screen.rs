use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb"))
        .args(args)
        .output()
        .expect("run qoredb")
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout was not JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

fn screen_args(root: &str, extra: &[&str]) -> Vec<String> {
    let mut args = vec![
        "screen".to_string(),
        root.to_string(),
        "--entities".to_string(),
        "6".to_string(),
        "--events-per-entity".to_string(),
        "4".to_string(),
        "--max-events".to_string(),
        "60".to_string(),
        "--max-logical-bytes".to_string(),
        "20000".to_string(),
        "--page-rows".to_string(),
        "3".to_string(),
        "--reopen-every".to_string(),
        "3".to_string(),
    ];
    args.extend(extra.iter().map(|value| value.to_string()));
    args
}

fn run_screen(root: &str, extra: &[&str]) -> Output {
    let args = screen_args(root, extra);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(&refs)
}

#[test]
fn screen_reports_real_durable_activity_and_makes_no_claim() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("screen-store");
    let output = run_screen(path_str(&root), &["--cleanup"]);
    assert!(
        output.status.success(),
        "screen failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = stdout_json(&output);
    assert_eq!(report["claim"], "none");
    assert_eq!(report["ok"], true);
    assert_eq!(report["screen"], "reduced-synthetic");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("\"phase\""),
        "phase progress should be observable on stderr"
    );

    let workload = &report["workload"];
    assert!(workload["transactions"].as_u64().unwrap_or(0) > 0);
    assert!(workload["events"].as_u64().unwrap_or(0) > 0);
    assert!(workload["late_transactions"].as_u64().unwrap_or(0) > 0);

    assert!(report["durability"]["reopens"].as_u64().unwrap_or(0) >= 2);
    assert_eq!(report["durability"]["reopen_failures"], 0);
    assert_eq!(report["durability"]["final_reopen_ok"], true);

    let logical = report["logical_vs_physical"]["logical_payload_bytes"]
        .as_u64()
        .unwrap_or(0);
    let physical = report["logical_vs_physical"]["stored_frame_bytes"]
        .as_u64()
        .unwrap_or(0);
    assert!(logical > 0, "logical payload bytes must be reported");
    assert!(physical > 0, "physical frame bytes must be reported");
    assert!(
        report["logical_vs_physical"]["device_bytes"].is_null(),
        "device bytes are explicitly not claimed"
    );
    assert!(
        report["logical_vs_physical"]["note"]
            .as_str()
            .is_some_and(|note| note.contains("not allocated"))
    );

    assert!(
        report["distribution"]["payload_bytes"]["count"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert!(
        report["distribution"]["events_per_transaction"]
            .as_object()
            .is_some_and(|map| !map.is_empty())
    );
    assert!(report["reads"]["point_samples"].as_u64().unwrap_or(0) >= 4);
    assert!(report["reads"]["feed_pages"].as_u64().unwrap_or(0) >= 1);
    assert!(report["reads"]["history_pages"].as_u64().unwrap_or(0) >= 1);
    assert!(report["reads"]["range_pages"].as_u64().unwrap_or(0) >= 1);

    let checks = report["checks"].as_array().expect("checks array");
    assert!(checks.len() >= 8);
    for check in checks {
        assert_eq!(check["ok"], true, "check failed: {}", check);
    }

    assert_eq!(report["cleanup"]["performed"], true);
    assert_eq!(report["cleanup"]["removed_authority"], true);
    assert_eq!(report["cleanup"]["root_removed"], true);
    assert!(
        !root.exists(),
        "--cleanup should remove the root it created"
    );
}

#[test]
fn screen_retains_store_without_cleanup_and_never_touches_unknown_paths() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("screen-store");
    let output = run_screen(path_str(&root), &[]);
    assert!(output.status.success(), "screen failed: {output:?}");
    let report = stdout_json(&output);
    assert_eq!(report["cleanup"]["performed"], false);
    assert!(root.exists(), "the store should be retained by default");

    // A non-empty root is refused before creating anything, so unknown files are
    // never removed.
    let occupied = temp.path().join("occupied");
    fs::create_dir_all(&occupied).unwrap();
    fs::write(occupied.join("keep.txt"), b"precious").unwrap();
    let refused = run_screen(path_str(&occupied), &["--cleanup"]);
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("does not exist"),
        "stderr: {}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(
        fs::read(occupied.join("keep.txt")).unwrap(),
        b"precious",
        "pre-existing files must never be removed"
    );
}

#[test]
fn screen_can_run_with_allocator_snapshot_recovery() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("screen-snapshot");
    let output = run_screen(
        path_str(&root),
        &["--recovery-mode", "allocator-snapshot", "--cleanup"],
    );
    assert!(
        output.status.success(),
        "screen failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = stdout_json(&output);
    assert_eq!(report["recovery_mode"], "allocator_snapshot");
    assert_eq!(report["ok"], true);
    assert_eq!(report["cleanup"]["root_removed"], true);
}

#[test]
fn screen_rejects_uncapped_claims_and_bad_flags() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("too-big");
    let huge = run(&["screen", path_str(&root), "--max-events", "1000000"]);
    assert!(!huge.status.success());
    assert!(
        String::from_utf8_lossy(&huge.stderr).contains("reduced screen cap"),
        "stderr: {}",
        String::from_utf8_lossy(&huge.stderr)
    );
    let unknown = run(&["screen", path_str(&root), "--not-a-flag", "1"]);
    assert!(!unknown.status.success());
    assert!(!root.exists());
}
