//! Valid replays, generated-path contract, relocation and negative verdicts.

use qoredb_goals::GoalError;
use serde_json::json;

use super::fixture;
use crate::performance::Side;
use crate::performance::release::{self, PLAN_SHA256, report_relpath};

#[test]
fn valid_saved_report_passes_and_binds_subject_and_pins() {
    let fixture = fixture::steady();
    let mut paths = Vec::new();
    let value = release::summary(
        &fixture.candidate_sha256,
        fixture.candidate_bytes,
        &fixture.raw,
        |path| {
            paths.push(path.to_string());
            fixture
                .files
                .get(path)
                .cloned()
                .ok_or_else(|| GoalError::NotFound(format!("missing {path}")))
        },
    )
    .expect("complete saved report is valid");
    assert_eq!(value["status"], json!("passed"));
    assert_eq!(value["passed"], json!(true));
    assert_eq!(value["same_executable"], json!(false));
    assert_eq!(value["control_sha256"], json!(fixture.control_sha256));
    assert_eq!(value["plan_sha256"], json!(PLAN_SHA256));
    assert_eq!(value["scenarios"], json!(2));
    assert_eq!(value["pairs"], json!(18));
    assert_eq!(value["diagnostics"]["verified_reports"], json!(36));
    assert_eq!(value["diagnostics"]["ungated_regressions"], json!([]));
    assert_eq!(value["diagnostics"]["failed_gated_checks"], json!([]));
    assert_eq!(
        value["nonqualification"],
        json!(crate::performance::NONQUALIFICATION)
    );

    let mut expected = Vec::new();
    for scenario in 0..2 {
        for repetition in 1..=9 {
            expected.push(report_relpath(scenario, repetition, Side::Baseline));
            expected.push(report_relpath(scenario, repetition, Side::Candidate));
        }
    }
    assert_eq!(expected.len(), 36);
    assert_eq!(expected[0], "01/r01-baseline/report.json");
    assert_eq!(expected[35], "02/r09-candidate/report.json");
    assert_eq!(paths, expected);
    assert!(
        paths
            .iter()
            .all(|path| { path.starts_with("01/r0") || path.starts_with("02/r0") })
    );
}

#[test]
fn same_executable_noise_run_is_reported_as_identical() {
    let fixture = fixture::same_executable();
    let value = fixture
        .replay()
        .expect("same executable is a valid noise run");
    assert_eq!(value["status"], json!("passed"));
    assert_eq!(value["passed"], json!(true));
    assert_eq!(value["same_executable"], json!(true));
    assert_eq!(value["diagnostics"]["same_executable"], json!(true));
}

#[test]
fn complete_set_relocation_is_accepted_through_generated_paths() {
    let fixture = fixture::steady().relocated("/relocated/qdb-bundle/performance");
    let value = fixture.replay().expect("whole-set relocation is benign");
    assert_eq!(value["status"], json!("passed"));
    assert_eq!(value["passed"], json!(true));
    assert_eq!(value["pairs"], json!(18));
}

#[test]
fn valid_gated_regression_is_failed_and_never_passed() {
    let fixture = fixture::gated_regression();
    let value = fixture
        .replay()
        .expect("a complete negative report is valid evidence");
    assert_eq!(value["status"], json!("failed"));
    assert_eq!(value["passed"], json!(false));
    let failed = value["diagnostics"]["failed_gated_checks"]
        .as_array()
        .expect("failed checks are listed");
    assert!(!failed.is_empty());
    assert!(failed.iter().any(|row| {
        row["scenario"] == "mixed-4x64-1024"
            && row["mode"] == "concurrent"
            && row["gated"] == true
            && row["metric"] == "committed_txns_per_s"
            && row["verdict"] == "regressed"
    }));
    assert_eq!(value["diagnostics"]["ungated_regressions"], json!([]));
    assert!(
        !value["diagnostics"]["failures"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn measured_only_regression_is_visible_but_does_not_gate() {
    let fixture = fixture::ungated_regression();
    let value = fixture.replay().expect("ungated regression stays valid");
    assert_eq!(value["status"], json!("passed"));
    assert_eq!(value["passed"], json!(true));
    assert_eq!(value["diagnostics"]["failed_gated_checks"], json!([]));
    let ungated = value["diagnostics"]["ungated_regressions"]
        .as_array()
        .expect("ungated regressions are listed");
    assert!(ungated.iter().any(|row| {
        row["mode"] == "serial"
            && row["gated"] == false
            && row["metric"] == "committed_txns_per_s"
            && row["verdict"] == "regressed"
    }));
}
