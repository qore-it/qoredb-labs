use std::fs;
use std::process::Command;

use serde_json::Value;

fn study_binary() -> &'static str {
    env!("CARGO_BIN_EXE_qoredb-audit-study")
}

fn run_study(args: &[&str]) -> std::process::Output {
    Command::new(study_binary())
        .args(args)
        .output()
        .expect("run audit study")
}

fn scratch() -> tempfile::TempDir {
    let base = std::path::Path::new("/tmp/opencode");
    fs::create_dir_all(base).expect("create /tmp/opencode scratch base");
    tempfile::Builder::new()
        .prefix("qoredb-sync-load-test-")
        .tempdir_in(base)
        .expect("scratch under /tmp/opencode")
}

fn json(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "study stdout was not JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn tiny_args(base: &str, flag: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = [
        "--initial-transactions",
        "4",
        "--payload-bytes",
        "1024",
        "--entities",
        "2",
        "--paced-cycles",
        "4",
        "--paced-interval-us",
        "5000",
        "--audit-rows",
        "2",
        "--audit-interval-us",
        "1000",
        "--repeats",
        "1",
        "--base",
        base,
        "--pretty",
    ]
    .iter()
    .map(|value| value.to_string())
    .collect();
    if let Some(flag) = flag {
        args.push(flag.into());
    }
    args
}

#[test]
fn sync_load_tiny_matrix_has_real_receipts_and_zero_off() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap(), Some("--sync-load-diagnostic"));
    args.push("--cleanup".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "sync-load failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["schema"], "qoredb-sync-load-study/v1");
    assert_eq!(report["claim"], "none");
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["promotion_eligible"], false);
    assert_eq!(report["maintenance_equivalent"], false);
    assert_eq!(report["rankable"], false);
    assert_eq!(report["gate"]["production_gate_admissible"], false);
    assert_eq!(report["config"]["sync_load_diagnostic"], true);
    assert_eq!(report["config"]["sidecar_file_bytes"], 67108864);
    assert_eq!(report["config"]["sidecar_op_bytes"], 262144);
    assert_eq!(report["config"]["sidecar_interval_us"], 8000);
    assert_eq!(report["config"]["planned_offers"], 10);

    let cells = report["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    assert_eq!(
        report["repeats"][0]["launch_order"],
        serde_json::json!([
            "scan_load_off",
            "scan_load_on",
            "allocator_snapshot_load_off",
            "allocator_snapshot_load_on"
        ])
    );
    let mut off = 0;
    let mut on = 0;
    for cell in cells {
        assert_eq!(cell["lane"], "off", "{cell}");
        assert_eq!(cell["audit_lease"], "none", "{cell}");
        assert_eq!(cell["audit_worker"], false, "{cell}");
        assert_eq!(cell["audit"]["audited_through"], 0, "{cell}");
        assert_eq!(cell["audit"]["pages"], 0, "{cell}");
        assert_eq!(cell["audit"]["service_ns"], 0, "{cell}");
        assert_eq!(cell["oracle_ok"], true, "{cell}");
        assert_eq!(cell["eligible"], true, "{cell}");
        assert_eq!(cell["promotion_eligible"], false, "{cell}");
        assert_eq!(cell["maintenance_equivalent"], false, "{cell}");
        assert_eq!(cell["rankable"], false, "{cell}");
        let load = &cell["load"];
        assert_eq!(load["prepared_file_bytes"], 67108864, "{cell}");
        assert_eq!(load["op_bytes"], 262144, "{cell}");
        assert_eq!(load["interval_us"], 8000, "{cell}");
        assert_eq!(load["planned"], 10, "{cell}");
        assert_eq!(load["initialization"]["outside_window"], true, "{cell}");
        assert_eq!(
            load["initialization"]["prepared_before_window"], true,
            "{cell}"
        );
        assert!(
            load["file"]
                .as_str()
                .is_some_and(|path| path.ends_with(&format!(
                    "load-repeat0-{}.bin",
                    cell["cell"].as_str().unwrap()
                ))),
            "{cell}"
        );
        assert!(
            load["initialization"]["prepared_unix_ns"]
                .as_u64()
                .zip(load["window_start_unix_ns"].as_u64())
                .is_some_and(|(prepared, window)| prepared <= window),
            "sidecar prep must finish before the window Unix stamp: {cell}"
        );
        assert!(load["edge_uncertainty_ns"].as_u64().is_some(), "{cell}");
        if cell["load_arm"] == "off" {
            off += 1;
            assert_eq!(load["enabled"], false, "{cell}");
            assert_eq!(load["thread"], false, "{cell}");
            assert_eq!(load["started_in_window"], 0, "{cell}");
            assert_eq!(load["completed_in_window"], 0, "{cell}");
            assert_eq!(load["completed_payload_bytes"], 0, "{cell}");
            assert_eq!(load["sync_ns"]["count"], 0, "{cell}");
            assert_eq!(load["accounting_ok"], true, "{cell}");
            assert!(load["error"].is_null(), "{cell}");
        } else {
            on += 1;
            let started = load["started_in_window"].as_u64().unwrap();
            let before = load["completed_in_window"].as_u64().unwrap();
            let after = load["completed_after_window"].as_u64().unwrap();
            let failed = load["failed"].as_u64().unwrap();
            let skipped = load["skipped"].as_u64().unwrap();
            let lost = load["lost"].as_u64().unwrap();
            assert_eq!(load["enabled"], true, "{cell}");
            assert_eq!(load["thread"], true, "{cell}");
            assert!(started >= 1, "real load receipt required: {cell}");
            assert!(before + after >= 1, "{cell}");
            assert_eq!(
                load["completed_payload_bytes"].as_u64(),
                Some(before * 262144),
                "{cell}"
            );
            assert_eq!(
                started + skipped + lost,
                10,
                "starts/skips/losses must account for the plan: {cell}"
            );
            assert_eq!(
                before + after + failed,
                started,
                "completions and failures must account for starts: {cell}"
            );
            assert_eq!(load["sync_ns"]["count"].as_u64(), Some(before + after));
            assert_eq!(load["accounting_ok"], true, "{cell}");
            assert!(load["error"].is_null(), "{cell}");
            let horizon = load["plan"]["horizon_ns"].as_u64().unwrap();
            assert!(load["start_first_ns"].as_u64().unwrap() < horizon, "{cell}");
            assert!(load["start_last_ns"].as_u64().unwrap() < horizon, "{cell}");
            assert!(
                load["stop_reason"] == "horizon" || load["stop_reason"] == "foreground_terminal",
                "{cell}"
            );
        }
    }
    assert_eq!(off, 2);
    assert_eq!(on, 2);

    let controls = report["controls"].as_array().unwrap();
    assert!(
        controls
            .iter()
            .all(|control| control["ok"] == Value::Bool(true)),
        "{controls:?}"
    );
    for name in [
        "load_fields_share_plan",
        "load_prep_before_window",
        "load_off_is_zero",
        "load_on_accounts",
        "load_starts_within_horizon",
        "load_completions_split",
        "non_rankable_control",
        "not_promotion_eligible",
    ] {
        assert!(
            controls.iter().any(|control| control["name"] == name),
            "missing control {name}: {controls:?}"
        );
    }
    assert_eq!(report["cleanup"]["workspace_removed"], true);
    assert_eq!(
        fs::read_dir(&base).expect("read base").count(),
        0,
        "cleanup must remove roots, evidence and sidecars"
    );
}

#[test]
fn sync_load_flags_are_mutually_exclusive_and_bounded() {
    let both = run_study(&["--sync-load-diagnostic", "--write-diagnostic"]);
    assert_eq!(both.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&both.stderr).contains("mutually exclusive"),
        "{}",
        String::from_utf8_lossy(&both.stderr)
    );
    let unknown = run_study(&["--sync-load-diagnostic", "--wat"]);
    assert_eq!(unknown.status.code(), Some(2));
    let bad_repeats = run_study(&["--sync-load-diagnostic", "--repeats", "0"]);
    assert_eq!(bad_repeats.status.code(), Some(2));
    let bad_ops = run_study(&[
        "--sync-load-diagnostic",
        "--initial-transactions",
        "4",
        "--paced-cycles",
        "4",
        "--max-client-ops",
        "1",
    ]);
    assert_eq!(bad_ops.status.code(), Some(2));
}

#[test]
fn default_and_write_diagnostic_are_untouched() {
    let temp = scratch();
    let default_base = temp.path().join("default");
    fs::create_dir(&default_base).expect("default base");
    let mut default_args = tiny_args(default_base.to_str().unwrap(), None);
    default_args.push("--cleanup".into());
    let default_refs: Vec<&str> = default_args.iter().map(String::as_str).collect();
    let default = run_study(&default_refs);
    assert!(default.status.success());
    let report = json(&default);
    assert_eq!(report["schema"], "qoredb-audit-study/v1");
    assert_eq!(report["ok"], true, "{report}");
    assert!(report["config"].get("sync_load_diagnostic").is_none());
    assert_eq!(report["cells"].as_array().unwrap().len(), 4);

    let diag_base = temp.path().join("diag");
    fs::create_dir(&diag_base).expect("diag base");
    let mut diag_args = tiny_args(diag_base.to_str().unwrap(), Some("--write-diagnostic"));
    diag_args.push("--cleanup".into());
    let diag_refs: Vec<&str> = diag_args.iter().map(String::as_str).collect();
    let diag = run_study(&diag_refs);
    assert!(diag.status.success());
    let report = json(&diag);
    assert_eq!(report["schema"], "qoredb-write-study/v1");
    assert_eq!(report["ok"], true, "{report}");
    assert!(report["config"].get("sync_load_diagnostic").is_none());
    assert_eq!(report["cells"].as_array().unwrap().len(), 6);
}
