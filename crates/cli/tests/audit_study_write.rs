use std::fs;
use std::path::{Path, PathBuf};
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
    let base = Path::new("/tmp/opencode");
    fs::create_dir_all(base).expect("create /tmp/opencode scratch base");
    tempfile::Builder::new()
        .prefix("qoredb-write-diag-test-")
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

fn tiny_args(base: &str, diagnostic: bool) -> Vec<String> {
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
    if diagnostic {
        args.push("--write-diagnostic".into());
    }
    args
}

fn evidence_files(base: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(base).expect("read base") {
        let entry = entry.expect("read base entry");
        if !entry.file_type().expect("entry type").is_dir() {
            continue;
        }
        for inner in fs::read_dir(entry.path()).expect("read workspace") {
            let inner = inner.expect("read workspace entry");
            let name = inner.file_name().to_string_lossy().into_owned();
            if name.ends_with(".ndjson") {
                files.push(inner.path());
            }
        }
    }
    files.sort();
    files
}

fn cell<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["cells"]
        .as_array()
        .expect("cells")
        .iter()
        .find(|cell| cell["cell"] == name)
        .unwrap_or_else(|| panic!("missing cell {name}"))
}

fn oracle_check_names(cell: &Value) -> Vec<String> {
    let mut names: Vec<String> = cell["oracle"]["checks"]
        .as_array()
        .expect("oracle checks")
        .iter()
        .map(|check| check["name"].as_str().expect("check name").to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn diagnostic_tiny_matrix_has_off_control_and_is_non_promotable() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap(), true);
    args.push("--cleanup".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "diagnostic failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["schema"], "qoredb-write-study/v1");
    assert_eq!(report["claim"], "none");
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["promotion_eligible"], false);
    assert_eq!(report["maintenance_equivalent"], false);
    assert_eq!(report["rankable"], false);
    assert_eq!(report["gate"]["production_gate_admissible"], false);
    assert_eq!(report["diagnostic"]["negative_control"], "audit_off");
    assert_eq!(report["config"]["write_diagnostic"], true);
    assert_eq!(report["config"]["control_arm"], "audit_off");

    let cells = report["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 6);
    assert_eq!(
        report["repeats"][0]["launch_order"],
        serde_json::json!([
            "scan_inline",
            "allocator_snapshot_inline",
            "scan_separate",
            "allocator_snapshot_separate",
            "scan_off",
            "allocator_snapshot_off"
        ])
    );
    let mut off = 0;
    for cell in cells {
        assert_eq!(cell["promotion_eligible"], false, "{cell}");
        assert_eq!(cell["maintenance_equivalent"], false, "{cell}");
        assert_eq!(cell["rankable"], false, "{cell}");
        assert_eq!(cell["oracle_ok"], true, "{cell}");
        assert_eq!(cell["bounded"], true, "{cell}");
        assert_eq!(cell["eligible"], true, "{cell}");
        assert_eq!(cell["error_count"], 0, "{cell}");
        assert!(
            cell["window"]["unix_span_ns"].as_u64().is_some(),
            "Unix span uncertainty must be reported: {cell}"
        );
        assert!(
            cell["window"]["unix_minus_monotonic_ns"].as_i64().is_some(),
            "Unix/monotonic uncertainty must be reported: {cell}"
        );
        if cell["lane"] == "off" {
            off += 1;
            assert_eq!(cell["audit_lease"], "none", "{cell}");
            assert_eq!(cell["audit_worker"], false, "{cell}");
            assert_eq!(cell["off_control"], true, "{cell}");
            assert_eq!(cell["audit"]["audited_through"], 0, "{cell}");
            assert_eq!(cell["audit"]["pages"], 0, "{cell}");
            assert_eq!(cell["audit"]["events"], 0, "{cell}");
            assert_eq!(cell["audit"]["decoded_bytes"], 0, "{cell}");
            assert_eq!(cell["audit"]["service_ns"], 0, "{cell}");
            assert_eq!(cell["audit"]["in_flight"], false, "{cell}");
            assert_eq!(
                cell["audit"]["target_head"], cell["final_head"],
                "off target must be the final published cut: {cell}"
            );
            assert_eq!(cell["audit"]["target"], cell["final_head"], "{cell}");
            assert_eq!(cell["audit"]["debt_age_valid"], true, "{cell}");
            assert_eq!(
                cell["audit"]["debt_age"]["oldest_unverified_sequence"], 1,
                "off keeps the seed cursor unverified: {cell}"
            );
            assert!(
                cell["audit"]["debt_age"]["oldest_unverified_age_ns"]
                    .as_u64()
                    .is_some(),
                "{cell}"
            );
            assert_eq!(
                cell["audit"]["debt_age"]["samples"].as_u64(),
                cell["completed_ops"].as_u64().map(|ops| ops + 2),
                "{cell}"
            );
        } else {
            assert_eq!(cell["audit_lease"], "reader", "{cell}");
            assert_eq!(cell["off_control"], false, "{cell}");
            assert_eq!(cell["audit_worker"], cell["lane"] == "separate", "{cell}");
        }
    }
    assert_eq!(off, 2);

    let comparisons = report["comparisons"].as_array().unwrap();
    assert_eq!(comparisons.len(), 6);
    assert!(
        comparisons
            .iter()
            .all(|pair| pair["comparable"] == Value::Bool(false)
                && pair["rankable"] == Value::Bool(false)),
        "{comparisons:?}"
    );
    assert!(
        comparisons
            .iter()
            .any(|pair| pair["control"] == Value::Bool(true)),
        "the off negative control must be identified: {comparisons:?}"
    );

    let controls = report["controls"].as_array().unwrap();
    assert!(
        controls
            .iter()
            .all(|control| control["ok"] == Value::Bool(true)),
        "{controls:?}"
    );
    for name in [
        "both_off_arms_per_repeat",
        "no_audit_lease_or_worker",
        "no_audit_zero_audit_work",
        "no_audit_target_is_final",
        "no_audit_debt_accounted",
        "non_rankable_control",
        "not_promotion_eligible",
    ] {
        assert!(
            controls.iter().any(|control| control["name"] == name),
            "missing control {name}: {controls:?}"
        );
    }

    assert_eq!(
        oracle_check_names(cell(&report, "scan_off")),
        oracle_check_names(cell(&report, "scan_inline")),
        "off must run the same post-window oracle"
    );
    assert_eq!(report["cleanup"]["workspace_removed"], true);
    assert_eq!(fs::read_dir(&base).expect("read base").count(), 0);
}

#[test]
fn diagnostic_off_rows_keep_zero_audit_cursor_and_monotonic_target() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let args = tiny_args(base.to_str().unwrap(), true);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "retained diagnostic failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    let files = evidence_files(&base);
    assert_eq!(files.len(), 6, "one evidence file per arm: {files:?}");
    let mut off_files = 0;
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy();
        if !name.contains("_off.ndjson") {
            continue;
        }
        off_files += 1;
        let cell_name = name
            .strip_prefix("evidence-repeat0-")
            .and_then(|value| value.strip_suffix(".ndjson"))
            .expect("evidence naming");
        let cell = cell(&report, cell_name);
        let text = fs::read_to_string(&path).expect("read evidence");
        let rows: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).expect("row JSON"))
            .collect();
        assert_eq!(
            rows.len() as u64,
            cell["client"]["telemetry"]["raw"]["rows"].as_u64().unwrap(),
            "{cell_name}"
        );
        let mut previous_target = 0u64;
        let mut previous_end = 0u64;
        for row in &rows {
            assert_eq!(row["audit"]["audited_through"], 0, "{cell_name}: {row}");
            assert_eq!(row["audit"]["pages"], 0, "{cell_name}: {row}");
            assert_eq!(row["audit"]["events"], 0, "{cell_name}: {row}");
            assert_eq!(row["audit"]["decoded_bytes"], 0, "{cell_name}: {row}");
            assert_eq!(row["audit"]["service_ns"], 0, "{cell_name}: {row}");
            assert_eq!(row["audit"]["in_flight"], false, "{cell_name}: {row}");
            let target = row["audit"]["target"].as_u64().expect("off target");
            assert!(
                target >= previous_target,
                "off target must be monotonic: {cell_name}: {row}"
            );
            previous_target = target;
            let end = row["product_end_ns"].as_u64().unwrap();
            assert!(end >= previous_end);
            previous_end = end;
            assert!(
                row["audit_sample_ns"].as_u64().unwrap() >= end,
                "audit sample must follow the product call: {row}"
            );
            assert!(row.get("payload").is_none(), "{row}");
            if row["op"] == "write" && row["outcome"] == "ok" {
                assert_eq!(
                    target,
                    row["write"]["sequence"].as_u64().unwrap(),
                    "published cut must join the write receipt: {row}"
                );
                assert_eq!(row["write"]["timing_present"], true, "{row}");
            }
        }
        assert_eq!(
            previous_target,
            cell["final_head"].as_u64().unwrap(),
            "{cell_name} must end at the final published cut"
        );
    }
    assert_eq!(off_files, 2, "both recovery modes need an off arm");
}

#[test]
fn diagnostic_malformed_flags_exit_with_usage_code() {
    let unknown = run_study(&["--write-diagnostic", "--wat"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&unknown.stderr).contains("unknown option"),
        "{}",
        String::from_utf8_lossy(&unknown.stderr)
    );
    let bad_cycles = run_study(&["--write-diagnostic", "--paced-cycles", "0"]);
    assert_eq!(bad_cycles.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad_cycles.stderr).contains("paced-cycles"),
        "{}",
        String::from_utf8_lossy(&bad_cycles.stderr)
    );
    let bad_repeats = run_study(&["--write-diagnostic", "--repeats", "0"]);
    assert_eq!(bad_repeats.status.code(), Some(2));
    let bad_ops = run_study(&[
        "--write-diagnostic",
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
fn default_matrix_stays_v1_without_diagnostic_fields() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap(), false);
    args.push("--cleanup".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "default study failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["schema"], "qoredb-audit-study/v1");
    assert_eq!(report["claim"], "none");
    assert_eq!(report["ok"], true, "{report}");
    assert!(report.get("promotion_eligible").is_none(), "{report}");
    assert!(report.get("diagnostic").is_none(), "{report}");
    assert!(report.get("rankable").is_none(), "{report}");
    assert!(
        report["config"].get("write_diagnostic").is_none(),
        "{report}"
    );
    assert_eq!(report["cells"].as_array().unwrap().len(), 4);
    let comparisons = report["comparisons"].as_array().unwrap();
    assert_eq!(comparisons.len(), 4);
    assert!(
        comparisons
            .iter()
            .all(|pair| pair["comparable"] == Value::Bool(true)),
        "{comparisons:?}"
    );
    assert_eq!(report["cleanup"]["workspace_removed"], true);
}
