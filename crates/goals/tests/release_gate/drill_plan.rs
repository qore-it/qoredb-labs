use qoredb_goals::{
    AssessmentOutcome, CheckStatus,
    release::{Plan, SUITES},
};
use serde_json::{Value, json};

use crate::fixture::{
    EVENTS, Fixture, HEAD, MIN_PEAK, PHYSICAL, PROVISIONED, TARGET, audit_bytes, backup_bytes,
    backup_bytes_with, build_drill_files, drill_check, feed_sha256, package_sha256,
};

#[test]
fn either_binary_substitution_or_partial_reconciliation_blocks_release() {
    let mut fixture = Fixture::new();
    fixture.drill.binary_sha256 = feed_sha256();
    fixture.refresh_receipts_and_artifacts();
    assert!(fixture.review().is_err());
    let mut fixture = Fixture::new();
    fixture.evidence.outcomes.independently_accepted -= 1;
    assert_eq!(
        fixture.review().unwrap().outcome,
        AssessmentOutcome::Refuted
    );
}

#[test]
fn rehashed_suite_does_not_get_to_change_the_planned_cases() {
    let mut fixture = Fixture::new();
    let mut doc: Value = serde_json::from_slice(&fixture.suites["build"]).unwrap();
    doc["cases"][0]["id"] = json!("invented");
    fixture
        .suites
        .insert("build".into(), serde_json::to_vec(&doc).unwrap());
    fixture.refresh_receipts_and_artifacts();
    assert!(fixture.review().is_err());
}

#[test]
fn drill_check_requires_matching_full_audit_and_backup_chain() {
    let fixture = Fixture::new();
    assert_eq!(fixture.drill.head, HEAD);
    assert_eq!(fixture.drill.events, EVENTS);
    assert_eq!(fixture.drill.logical_payload_bytes, TARGET);
    assert_eq!(fixture.drill.physical_bytes, PHYSICAL);
    assert_eq!(fixture.drill.minimum_peak_bytes, MIN_PEAK);
    assert_eq!(fixture.drill.feed_sha256, feed_sha256());
    assert_eq!(fixture.drill.package_sha256, package_sha256());
    assert_eq!(fixture.drill_files.len(), 5);

    let mut files = fixture.drill_files.clone();
    files[4] = audit_bytes(TARGET - 1);
    let error = drill_check(&files).expect_err("restored audit mismatch");
    assert!(
        error
            .to_string()
            .contains("source and restored main-history audits must match"),
        "{error}"
    );

    let mut files = fixture.drill_files.clone();
    files[2] = backup_bytes_with(
        TARGET,
        PHYSICAL + 1,
        "allocator_snapshot",
        &package_sha256(),
    );
    let error = drill_check(&files).expect_err("verify mismatch");
    assert!(
        error
            .to_string()
            .contains("backup, verification and restore disagree"),
        "{error}"
    );

    let mut files = fixture.drill_files.clone();
    let bad = backup_bytes_with(TARGET, PHYSICAL, "warm", &package_sha256());
    files[1] = bad.clone();
    files[2] = bad.clone();
    files[3] = bad;
    let error = drill_check(&files).expect_err("unsupported recovery mode");
    assert!(
        error
            .to_string()
            .contains("backup does not match the audited store"),
        "{error}"
    );

    let mut files = fixture.drill_files.clone();
    files[0] = audit_bytes(TARGET - 1);
    files[1] = backup_bytes(TARGET - 1);
    files[2] = files[1].clone();
    files[3] = files[1].clone();
    files[4] = files[0].clone();
    let altered = drill_check(&files).expect("consistent altered audit");
    assert_eq!(altered.logical_payload_bytes, TARGET - 1);
}

#[test]
fn target_minus_one_logical_capacity_is_refused() {
    let mut fixture = Fixture::new();
    fixture.set_logical(TARGET - 1);
    let review = fixture.review().expect("target-1 review");
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    assert_eq!(review.missing_logical_bytes, 1);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "drill falls short by 1 logical bytes"),
        "{:?}",
        review.blockers
    );
    let assessment = review.assessment.as_ref().expect("assessment");
    let capacity = assessment
        .checks
        .iter()
        .find(|check| check.id == "capacity")
        .expect("capacity check");
    assert_eq!(capacity.status, CheckStatus::Refuted);
    assert!(capacity.detail.contains(&(TARGET - 1).to_string()));
    assert!(review.blockers.iter().any(|b| b.starts_with("capacity: ")));
}

#[test]
fn plan_boundaries_and_limits_are_enforced() {
    let fixture = Fixture::new();
    let base: Value = serde_json::from_slice(&fixture.plan_raw).expect("plan value");
    let parse = |value: Value| Plan::parse(&serde_json::to_vec(&value).expect("encode plan"));

    for (target, ok) in [
        (1_000_000_000_000u64, true),
        (10_000_000_000_000, true),
        (999_999_999_999, false),
        (10_000_000_000_001, false),
    ] {
        let mut value = base.clone();
        value["target_logical_bytes"] = json!(target);
        assert_eq!(parse(value).is_ok(), ok, "target {target}");
    }
    for (reserve, ok) in [(20u64, true), (80, true), (19, false), (81, false)] {
        let mut value = base.clone();
        value["reserve_percent"] = json!(reserve);
        assert_eq!(parse(value).is_ok(), ok, "reserve {reserve}");
    }
    let mut value = base.clone();
    value["limits"]["min_soak_seconds"] = json!(86_399);
    assert!(parse(value).is_err());
    let mut value = base.clone();
    value["limits"]["min_soak_seconds"] = json!(86_400);
    assert!(parse(value).is_ok());

    let mut value = base.clone();
    let setup = value["limits"]["setup_sha256"].clone();
    value["limits"]["dataset_sha256"] = setup;
    assert!(parse(value).is_err());

    let mut value = base.clone();
    value["limits"]["provisioned_bytes"] = json!(0);
    assert!(parse(value).is_err());

    let mut value = base.clone();
    value["limits"]["provisioned_bytes"] = json!(PROVISIONED);
    assert!(parse(value).is_ok());

    let mut value = base.clone();
    value["candidate"] = json!(0);
    assert!(parse(value).is_err());

    let mut value = base.clone();
    value["schema"] = json!("qoredb-goals/single-node-plan/v2");
    assert!(parse(value).is_err());

    let mut value = base;
    value["unexpected"] = json!(true);
    assert!(parse(value).is_err());

    let files = build_drill_files(TARGET);
    assert!(drill_check(&files).is_ok());
    let names: Vec<&str> = SUITES.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.len(), 6);
}
