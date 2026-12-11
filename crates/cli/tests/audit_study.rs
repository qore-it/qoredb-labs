use std::collections::HashMap;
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
    let base = std::path::Path::new("/tmp/opencode");
    fs::create_dir_all(base).expect("create /tmp/opencode scratch base");
    tempfile::Builder::new()
        .prefix("qoredb-audit-test-")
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

fn tiny_args(base: &str) -> Vec<String> {
    [
        "--initial-transactions",
        "4",
        "--payload-bytes",
        "1024",
        "--entities",
        "2",
        "--paced-cycles",
        "8",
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
        "--cleanup",
        "--pretty",
    ]
    .iter()
    .map(|value| value.to_string())
    .collect()
}

/// Tiny plan that retains evidence so raw rows can be inspected.
fn retain_args(base: &str) -> Vec<String> {
    tiny_args(base)
        .into_iter()
        .filter(|a| a != "--cleanup")
        .collect()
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

#[test]
fn tiny_paired_matrix_is_correct_bounded_and_a_non_claim() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let args = tiny_args(base.to_str().unwrap());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "study failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["schema"], "qoredb-audit-study/v1");
    assert_eq!(report["claim"], "none");
    assert_eq!(report["not_an_slo"], true);
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["config"]["initial_transactions"], 4);
    assert_eq!(report["config"]["offered_cycles"], 8);
    assert_eq!(report["config"]["ops_per_cycle"], 4);
    assert_eq!(report["config"]["audit_rows"], 2);
    assert_eq!(report["config"]["audit_interval_us"], 1000);
    assert_eq!(report["controls"][0]["name"], "all_cells_present");
    assert!(
        report["controls"]
            .as_array()
            .unwrap()
            .iter()
            .all(|control| control["ok"] == Value::Bool(true)),
        "{report}"
    );
    assert_eq!(report["cleanup"]["workspace_removed"], true);
    assert_eq!(
        fs::read_dir(&base).expect("read base").count(),
        0,
        "cleanup must leave the invocation base empty"
    );

    let cells = report["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    let mut lanes = Vec::new();
    let mut modes = Vec::new();
    let mut digests = Vec::new();
    for cell in cells {
        assert_eq!(cell["repeat"], 0);
        assert_eq!(cell["guard"], "qoredb-audit-oracle/v1", "{cell}");
        assert_eq!(cell["offered_ops"], 32, "{cell}");
        assert_eq!(cell["completed_ops"], 32, "{cell}");
        assert_eq!(cell["committed"], 8, "{cell}");
        assert_eq!(cell["error_count"], 0, "{cell}");
        assert_eq!(cell["final_head"], 12, "{cell}");
        assert_eq!(cell["oracle_ok"], true, "{cell}");
        assert_eq!(cell["bounded"], true, "{cell}");
        assert_eq!(cell["eligible"], true, "{cell}");
        assert_eq!(cell["stop_reason"], Value::Null, "{cell}");
        assert!(
            cell["p99_ns"].as_u64().is_some_and(|p99| p99 > 0),
            "p99 must be measured: {cell}"
        );
        let digest = cell["input_digest"].as_str().unwrap();
        assert_eq!(digest.len(), 64, "{cell}");
        assert!(
            digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "{digest}"
        );
        digests.push(digest.to_string());
        assert_eq!(cell["audit"]["target_head"], 12, "{cell}");
        assert_eq!(cell["audit"]["target_present"], true, "{cell}");
        assert_eq!(cell["audit"]["target_head"], cell["final_head"], "{cell}");
        assert_eq!(
            cell["audit"]["lag"].as_u64(),
            Some(
                cell["audit"]["target_head"]
                    .as_u64()
                    .unwrap()
                    .saturating_sub(cell["audit"]["audited_through"].as_u64().unwrap())
            ),
            "{cell}"
        );
        assert!(
            cell["audit"]["audited_through"]
                .as_u64()
                .is_some_and(|through| through <= 12),
            "{cell}"
        );
        let pages = cell["audit"]["pages"].as_u64().unwrap();
        let through = cell["audit"]["audited_through"].as_u64().unwrap();
        assert!(pages <= through && through <= 2 * pages, "{cell}");
        assert_eq!(cell["audit"]["error"], Value::Null, "{cell}");
        assert!(cell["audit"]["in_flight"].is_boolean(), "{cell}");
        assert_eq!(cell["expected_head_from_committed"], 12, "{cell}");
        assert_eq!(cell["head_matches_expected_and_oracle"], true, "{cell}");
        assert_eq!(cell["evidence_integrity_ok"], true, "{cell}");
        assert_eq!(cell["stats_uncapped"], true, "{cell}");
        assert_eq!(cell["oracle_ok"], true, "{cell}");
        assert_eq!(cell["root_removed"], true, "{cell}");
        assert_class_timing(cell);
        assert_debt_geometry(cell);
        lanes.push(cell["lane"].as_str().unwrap().to_string());
        modes.push(cell["recovery_mode"].as_str().unwrap().to_string());
    }
    lanes.sort();
    lanes.dedup();
    assert_eq!(lanes, ["inline", "separate"]);
    modes.sort();
    modes.dedup();
    assert_eq!(modes, ["allocator_snapshot", "scan"]);
    digests.sort();
    digests.dedup();
    assert_eq!(digests.len(), 1, "one repeat shares one input digest");

    let comparisons = report["comparisons"].as_array().unwrap();
    assert_eq!(comparisons.len(), 4);
    assert!(
        comparisons
            .iter()
            .all(|pair| pair["comparable"] == Value::Bool(true)),
        "{comparisons:?}"
    );
}

#[test]
fn malformed_arguments_exit_with_usage_code() {
    let unknown = run_study(&["--wat"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&unknown.stderr).contains("unknown option"),
        "{}",
        String::from_utf8_lossy(&unknown.stderr)
    );
    let bad_cycles = run_study(&["--paced-cycles", "0"]);
    assert_eq!(bad_cycles.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad_cycles.stderr).contains("paced-cycles"),
        "{}",
        String::from_utf8_lossy(&bad_cycles.stderr)
    );
}

#[test]
fn a_non_directory_base_is_refused_before_any_cell() {
    let temp = scratch();
    let base = temp.path().join("base-file");
    fs::write(&base, b"not a directory").unwrap();
    let args = tiny_args(base.to_str().unwrap());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not a directory"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(base.is_file(), "the refused base must be untouched");
}

#[test]
fn exact_write_byte_cap_permits_the_whole_plan() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap());
    args.push("--max-write-bytes".into());
    args.push("8192".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "exact cap failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["ok"], true, "{report}");
    for cell in report["cells"].as_array().unwrap() {
        assert_eq!(cell["bounded"], true, "{cell}");
        assert_eq!(cell["eligible"], true, "{cell}");
        assert_eq!(cell["completed_ops"], 32, "{cell}");
        assert_eq!(cell["committed"], 8, "{cell}");
        assert_eq!(cell["stop_reason"], Value::Null, "{cell}");
    }
}

#[test]
fn capped_evidence_withholds_bounds_and_ranking() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap());
    args.push("--max-evidence-bytes".into());
    args.push("1".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert_eq!(output.status.code(), Some(1));
    let report = json(&output);
    assert_eq!(report["ok"], false, "{report}");
    for cell in report["cells"].as_array().unwrap() {
        assert_eq!(cell["evidence"]["enabled"], true, "{cell}");
        assert_eq!(cell["evidence"]["capped"], true, "{cell}");
        assert!(cell["evidence"]["dropped"].as_u64().unwrap() > 0, "{cell}");
        assert_eq!(cell["evidence_integrity_ok"], false, "{cell}");
        assert_eq!(cell["bounded"], false, "{cell}");
        assert_eq!(cell["eligible"], false, "{cell}");
        assert_eq!(cell["audit"]["debt_age_valid"], true, "{cell}");
        assert_eq!(cell["audit"]["debt_age"]["samples"], 34, "{cell}");
        assert_eq!(cell["client"]["telemetry"]["raw"]["rows"], 32, "{cell}");
        assert_eq!(
            cell["client"]["telemetry"]["raw"]["stamps_monotonic"], true,
            "{cell}"
        );
        assert_eq!(
            cell["client"]["telemetry"]["audit_sampling"]["valid"], true,
            "{cell}"
        );
    }
    for pair in report["comparisons"].as_array().unwrap() {
        assert_eq!(pair["comparable"], false, "{pair}");
    }
    let controls = report["controls"].as_array().unwrap();
    assert!(
        controls
            .iter()
            .any(|control| control["name"] == "evidence_rows_uncapped"
                && control["ok"] == Value::Bool(false)),
        "{controls:?}"
    );
}

#[test]
fn no_evidence_is_explicitly_reported_and_still_rankable() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let mut args = tiny_args(base.to_str().unwrap());
    args.push("--no-evidence".into());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "no-evidence run failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["ok"], true, "{report}");
    for cell in report["cells"].as_array().unwrap() {
        assert_eq!(cell["evidence"]["enabled"], false, "{cell}");
        assert_eq!(cell["evidence"]["reason"], "--no-evidence", "{cell}");
        assert_eq!(cell["evidence"]["integrity_ok"], true, "{cell}");
        assert_eq!(cell["stats_uncapped"], true, "{cell}");
        assert_eq!(cell["bounded"], true, "{cell}");
    }
}

#[test]
fn help_declares_the_report_schema_and_non_claim() {
    let output = run_study(&["--help"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("qoredb-audit-study/v1"), "{text}");
    assert!(text.contains("claim \"none\""), "{text}");
    assert!(text.contains("192 paced cycles"), "{text}");
}

fn assert_class_timing(cell: &Value) {
    let telemetry = &cell["client"]["telemetry"];
    assert_eq!(telemetry["write_timing"]["complete"], true, "{cell}");
    assert_eq!(telemetry["raw"]["rows"], cell["completed_ops"], "{cell}");
    assert_eq!(telemetry["raw"]["stamps_monotonic"], true, "{cell}");
    assert_eq!(telemetry["raw"]["timing_coherent"], true, "{cell}");
    assert_eq!(telemetry["raw"]["first_offered_ns"], 0, "{cell}");
    for class in ["write", "point_latest", "range_page", "feed_page"] {
        let counts = &telemetry["classes"][class];
        assert_eq!(counts["errors"], 0, "{class} {cell}");
        assert_eq!(counts["completed"], counts["attempted"], "{class} {cell}");
        let queue = counts["queue_ns_total"].as_u64().unwrap();
        let product = counts["product_ns_total"].as_u64().unwrap();
        assert_eq!(
            counts["completion_ns_total"].as_u64().unwrap(),
            queue + product,
            "{class} completion must split into queue plus product: {cell}"
        );
    }
}

fn assert_debt_geometry(cell: &Value) {
    let debt = &cell["audit"]["debt_age"];
    assert_eq!(cell["audit"]["debt_age_valid"], true, "{cell}");
    let completed = cell["completed_ops"].as_u64().unwrap();
    let samples = debt["samples"].as_u64().unwrap();
    assert_eq!(samples, completed + 2, "{cell}");
    let sampling = &cell["client"]["telemetry"]["audit_sampling"];
    assert_eq!(sampling["samples"], samples, "{cell}");
    let window = debt["window_end_ns"].as_u64().unwrap();
    assert!(window > 0, "{cell}");
    let gap = debt["max_sample_gap_ns"].as_u64().unwrap();
    assert!(gap > 0 && gap <= window, "{cell}");
    let peak = debt["peak_sampled_oldest_ns"].as_u64().unwrap();
    assert!(peak <= window, "{cell}");
    let age = debt["oldest_unverified_age_ns"].as_u64();
    let sequence = debt["oldest_unverified_sequence"].as_u64();
    assert_eq!(age.is_some(), sequence.is_some(), "{cell}");
    if let (Some(age), Some(sequence)) = (age, sequence) {
        assert_eq!(
            sequence,
            cell["audit"]["audited_through"].as_u64().unwrap() + 1,
            "{cell}"
        );
        assert!(age <= peak && age <= window, "{cell}");
    }
    assert!(cell["window"]["start_unix_ns"].as_u64().is_some(), "{cell}");
    assert!(cell["window"]["end_unix_ns"].as_u64().is_some(), "{cell}");
}

#[test]
fn raw_evidence_has_one_row_per_attempted_operation_and_derivable_stamps() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let args = retain_args(base.to_str().unwrap());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "retained-evidence run failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    let files = evidence_files(&base);
    assert_eq!(files.len(), 4, "one evidence file per cell: {files:?}");
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let cell_name = name
            .strip_prefix("evidence-repeat0-")
            .and_then(|value| value.strip_suffix(".ndjson"))
            .expect("evidence file naming");
        let cell = report["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|cell| cell["cell"] == cell_name)
            .unwrap_or_else(|| panic!("no report cell for {cell_name}"));
        let text = fs::read_to_string(&path).expect("read evidence");
        let rows: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).expect("evidence row is JSON"))
            .collect();
        assert_eq!(
            rows.len() as u64,
            cell["client"]["telemetry"]["raw"]["rows"].as_u64().unwrap(),
            "{cell_name}"
        );
        let mut classes: HashMap<&str, Vec<u64>> = HashMap::new();
        let mut previous_offered = 0u64;
        let mut previous_end = 0u64;
        for row in &rows {
            let offered = row["offered_ns"].as_u64().unwrap();
            let start = row["product_start_ns"].as_u64().unwrap();
            let end = row["product_end_ns"].as_u64().unwrap();
            assert!(offered >= previous_offered, "{cell_name}: {row}");
            assert!(start >= offered, "{cell_name}: {row}");
            assert!(end >= start, "{cell_name}: {row}");
            assert!(start >= previous_end, "{cell_name}: {row}");
            previous_offered = offered;
            previous_end = end;
            assert_eq!(row["completion_ns"].as_u64().unwrap(), end - offered);
            assert_eq!(row["queue_ns"].as_u64().unwrap(), start - offered);
            assert_eq!(row["product_ns"].as_u64().unwrap(), end - start);
            assert!(row.get("payload").is_none(), "no payload: {row}");
            let class = row["op"].as_str().unwrap();
            classes.entry(class).or_default().push(end - offered);
            if class == "write" {
                assert!(row["write"].is_object(), "{cell_name}: {row}");
                if row["outcome"] == "ok" {
                    assert_eq!(row["write"]["timing_present"], true, "{row}");
                    assert!(row["write"]["sequence"].as_u64().is_some(), "{row}");
                    assert!(
                        row["write"]["writer_acquire_ns"].as_u64().is_some(),
                        "{row}"
                    );
                    assert!(
                        row["write"]["durable_commit_ns"].as_u64().is_some(),
                        "{row}"
                    );
                    assert_eq!(row["write"]["ack_ns"].as_u64().unwrap(), end, "{row}");
                }
            }
        }
        assert_eq!(classes.len(), 4, "{cell_name}");
        for (class, mut samples) in classes {
            let summary = &cell["client"]["telemetry"]["classes"][class];
            samples.sort_unstable();
            let index = ((samples.len() as f64 - 1.0) * 0.99).round() as usize;
            assert_eq!(summary["attempted"], samples.len(), "{cell_name} {class}");
            assert_eq!(summary["completion_p99_ns"], samples[index]);
        }
    }
}
