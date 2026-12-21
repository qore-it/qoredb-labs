use crate::fixture::Fixture;
use qoredb_goals::{AssessmentOutcome, canonical::sha256_hex, release::DEFAULT};
use serde_json::{Value, json};
use std::process::Command;

fn goals() -> Command {
    Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
}

#[test]
fn the_near_term_plan_cannot_replace_the_product_gate() {
    let report = goals().args(["release-plan", "--json"]).output().unwrap();
    assert!(report.status.success());
    let plan: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(plan["plan_sha256"], sha256_hex(DEFAULT));
    assert_eq!(plan["plan"]["target_logical_bytes"], 3_000_000_000_000u64);
    assert_eq!(
        plan["sizing_scenarios_not_evidence"][0]["provisioned_before_scratch_bytes"],
        11_250_000_000_000u64
    );
    assert_eq!(plan["deployment_authorized"], false);
    for args in [
        &[
            "gate",
            "--profile",
            "../../examples/release-single-node.json",
        ][..],
        &["release-plan", "--profile", "research"][..],
        &["verify-release", "--bundle", ".", "--sha256", "not-pinned"][..],
        &["stage-release", "--revision", "@", "--out", "unused"][..],
    ] {
        let output = goals().args(args).output().unwrap();
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn changing_the_case_inventory_before_staging_requires_a_new_pin() {
    let fixture = Fixture::new();
    let mut plan: Value = serde_json::from_slice(&fixture.plan_raw).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("owner.json");
    std::fs::write(&file, &fixture.plan_raw).unwrap();
    let command = || {
        goals()
            .args(["release-plan", "--json", "--plan"])
            .arg(&file)
            .output()
            .unwrap()
    };
    let report = command();
    assert!(report.status.success());
    let result: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(result["limits_configured"], true);
    assert_eq!(result["field_gate"]["checks"].as_array().unwrap().len(), 46);
    assert_eq!(result["plan_sha256"], fixture.candidate.plan_sha256);
    for inventory in [
        json!([]),
        json!(["duplicate", "duplicate"]),
        json!(["../path"]),
    ] {
        plan["limits"]["suite_cases"]["build"] = inventory;
        std::fs::write(&file, serde_json::to_vec(&plan).unwrap()).unwrap();
        assert!(!command().status.success());
    }
}

#[test]
fn a_three_copy_shortfall_blocks_without_any_owner_reports() {
    let fixture = Fixture::new();
    let mut plan: Value = serde_json::from_slice(&fixture.plan_raw).unwrap();
    plan["limits"]["provisioned_bytes"] = json!(18_749_999_999_999u64);
    let raw = serde_json::to_vec(&plan).unwrap();
    let mut candidate = fixture.candidate;
    candidate.plan_sha256 = sha256_hex(&raw);
    let review = candidate
        .review(&raw, Some(&fixture.drill), None, |_| unreachable!())
        .unwrap();
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    assert!(review.blockers.iter().any(|b| b.contains("three-copy")));
}
