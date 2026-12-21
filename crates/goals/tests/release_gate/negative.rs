use qoredb_goals::{
    AssessmentOutcome, Bound, BoundDirection, CheckStatus, RunMode, SourceKind, TaskKey,
    canonical::sha256_hex,
    release::{Candidate, DEFAULT, Plan},
};
use serde_json::Value;

use crate::fixture::{Fixture, TARGET};

#[test]
fn local_smoke_alone_is_incomplete_not_eligible() {
    let fixture = Fixture::new();
    let review = fixture.review_with(None, None).expect("smoke review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    assert!(review.assessment.is_none());
    assert_eq!(review.missing_logical_bytes, TARGET);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "full source, backup, verification, restore and restored audit missing"),
        "{:?}",
        review.blockers
    );
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "independent field evidence and release suites missing")
    );

    let drill_only = fixture
        .review_with(Some(&fixture.drill), None)
        .expect("drill-only review");
    assert_eq!(drill_only.outcome, AssessmentOutcome::Incomplete);
    assert_eq!(drill_only.missing_logical_bytes, 0);
    assert!(
        drill_only
            .blockers
            .iter()
            .any(|b| b.contains("independent field evidence"))
    );

    let error = fixture
        .review_with(None, Some(&fixture.evidence))
        .expect_err("evidence needs drill");
    assert!(
        error.to_string().contains("requires a matching --drill"),
        "{error}"
    );
}

#[test]
fn failed_candidate_approvals_are_refused() {
    let mut fixture = Fixture::new();
    fixture.candidate.store_passed = false;
    let review = fixture.review().expect("review");
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "store regression failed")
    );
    assert!(
        review
            .assessment
            .as_ref()
            .is_some_and(|a| a.outcome == AssessmentOutcome::EligibleForReview)
    );

    fixture.candidate.store_passed = true;
    fixture.candidate.performance_passed = false;
    let review = fixture.review().expect("review");
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "paired performance regression failed")
    );
}

#[test]
fn missing_operating_limits_are_excluded() {
    let default_plan = Plan::parse(DEFAULT).expect("default plan");
    assert!(default_plan.limits.is_none());
    let fixture = Fixture::new();
    let candidate = Candidate {
        manifest_sha256: fixture.candidate.manifest_sha256.clone(),
        binary_sha256: fixture.candidate.binary_sha256.clone(),
        plan_sha256: sha256_hex(DEFAULT),
        store_passed: true,
        performance_passed: true,
    };
    let review = candidate
        .review(DEFAULT, None, None, |_| Ok(Vec::new()))
        .expect("unfrozen review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    assert!(review.assessment.is_none());
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b == "operating limits and installation not frozen"),
        "{:?}",
        review.blockers
    );
    assert_eq!(review.missing_logical_bytes, TARGET);
    let error = candidate
        .review(
            DEFAULT,
            Some(&fixture.drill),
            Some(&fixture.evidence),
            |name| fixture.suite(name),
        )
        .expect_err("frozen limits required");
    assert!(
        error.to_string().contains("frozen operating limits"),
        "{error}"
    );
}

#[test]
fn unsupported_control_profiles_are_refused() {
    let mut fixture = Fixture::new();
    fixture.evidence.boundary.qualified_profile = "qoredb.single-node.v2".into();
    let error = fixture.review().expect_err("boundary profile");
    assert!(
        error
            .to_string()
            .contains("does not match this profile, dataset or retained history"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture.evidence.environment.profile = "qoredb.multi-pb".into();
    let error = fixture.review().expect_err("environment profile");
    assert!(
        error
            .to_string()
            .contains("does not match this profile, dataset or retained history"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture.evidence.task = TaskKey::new("qoredb.multi-pb", "release");
    let error = fixture.review().expect_err("task profile");
    assert!(
        error
            .to_string()
            .contains("does not match this profile, dataset or retained history"),
        "{error}"
    );
}

#[test]
fn differing_manifests_are_refused() {
    let mut fixture = Fixture::new();
    fixture.candidate.manifest_sha256 = sha256_hex(b"other-release-manifest");
    let error = fixture.review().expect_err("candidate manifest");
    assert!(
        error
            .to_string()
            .contains("wrong release subject, plan or suite inventory"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture
        .evidence
        .verification
        .as_mut()
        .unwrap()
        .subject_sha256 = sha256_hex(b"other-release-manifest");
    let error = fixture.review().expect_err("evidence manifest");
    assert!(
        error
            .to_string()
            .contains("wrong release subject, plan or suite inventory"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    let mut results: Value = serde_json::from_slice(&fixture.suites["build"]).unwrap();
    results["subject_sha256"] = Value::String(sha256_hex(b"other-release-manifest"));
    fixture
        .suites
        .insert("build".into(), serde_json::to_vec(&results).unwrap());
    fixture.refresh_receipts_and_artifacts();
    let error = fixture.review().expect_err("suite manifest");
    assert!(
        error
            .to_string()
            .contains("release suite belongs to another run or installation"),
        "{error}"
    );
}

#[test]
fn altered_suite_raw_and_mismatched_counts_are_refused() {
    let mut fixture = Fixture::new();
    fixture.suites.get_mut("load").unwrap().push(b' ');
    let error = fixture.review().expect_err("altered raw suite");
    assert!(
        error.to_string().contains("release suite digest changed"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture.report_mut("recovery").checked = 1;
    fixture.refresh_receipts_and_artifacts();
    let error = fixture.review().expect_err("checked mismatch");
    assert!(
        error
            .to_string()
            .contains("invalid release suite observations or totals"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture.report_mut("build").failed = 1;
    fixture.refresh_receipts_and_artifacts();
    let error = fixture.review().expect_err("failed mismatch");
    assert!(
        error
            .to_string()
            .contains("invalid release suite observations or totals"),
        "{error}"
    );

    let mut fixture = Fixture::new();
    fixture.report_mut("history").planned = 3;
    fixture.refresh_receipts_and_artifacts();
    assert!(fixture.review().is_err(), "changed the frozen plan");
    let mut fixture = Fixture::new();
    let mut results: Value = serde_json::from_slice(&fixture.suites["history"]).unwrap();
    results["cases"].as_array_mut().unwrap().pop();
    fixture
        .suites
        .insert("history".into(), serde_json::to_vec(&results).unwrap());
    fixture.report_mut("history").checked = 1;
    fixture.refresh_receipts_and_artifacts();
    let review = fixture.review().expect("partial suite review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    assert_ne!(review.outcome, AssessmentOutcome::Refuted);
    let assessment = review.assessment.as_ref().expect("assessment");
    let check = assessment
        .checks
        .iter()
        .find(|check| check.id == "history")
        .expect("history check");
    assert_eq!(check.status, CheckStatus::Missing);
    assert!(
        check.detail.contains("1/2 cases checked"),
        "{}",
        check.detail
    );
}

#[test]
fn failed_real_workload_metrics_are_refused() {
    for (metric, value) in [
        ("commit_p99_us", 5_001.0),
        ("durable_payload_bps", 9_999_999.0),
    ] {
        let mut fixture = Fixture::new();
        fixture.evidence.metrics.get_mut(metric).unwrap().value = value;
        let review = fixture.review().expect("metric review");
        assert_eq!(review.outcome, AssessmentOutcome::Refuted, "{metric}");
        let id = format!("{metric}.bound");
        assert!(
            review
                .blockers
                .iter()
                .any(|blocker| blocker.starts_with(&format!("{id}: "))),
            "{metric}: {:?}",
            review.blockers
        );
        let assessment = review.assessment.as_ref().expect("assessment");
        let check = assessment
            .checks
            .iter()
            .find(|check| check.id == id)
            .expect("bound check");
        assert_eq!(check.status, CheckStatus::Refuted, "{metric}");
    }
}

#[test]
fn weaker_or_changed_bounds_are_refused() {
    for (metric, bound) in [
        (
            "commit_p99_us",
            Bound {
                direction: BoundDirection::AtMost,
                limit: 6_000.0,
            },
        ),
        (
            "commit_p99_us",
            Bound {
                direction: BoundDirection::AtLeast,
                limit: 5_000.0,
            },
        ),
        (
            "durable_payload_bps",
            Bound {
                direction: BoundDirection::AtLeast,
                limit: 9_990_000.0,
            },
        ),
    ] {
        let mut fixture = Fixture::new();
        fixture.evidence.bounds.insert(metric.into(), bound);
        let error = fixture.review().expect_err("changed bound");
        assert!(
            error
                .to_string()
                .contains(&format!("{metric} bound changed since staging")),
            "{error}"
        );
    }
}

#[test]
fn synthetic_source_wrong_units_and_missing_requirements_are_refused() {
    let mut fixture = Fixture::new();
    fixture.evidence.dataset.source_kind = SourceKind::SyntheticScreen;
    fixture.refresh_receipts_and_artifacts();
    let review = fixture.review().expect("synthetic review");
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    let source_check = review
        .assessment
        .as_ref()
        .unwrap()
        .checks
        .iter()
        .find(|check| check.id == "source")
        .expect("source check");
    assert_eq!(source_check.status, CheckStatus::Refuted);
    assert!(source_check.detail.contains("synthetic_screen"));
    assert!(review.blockers.iter().any(|b| b.starts_with("source: ")));

    let mut fixture = Fixture::new();
    fixture
        .evidence
        .metrics
        .get_mut("soak_seconds")
        .unwrap()
        .unit = "ms".into();
    let review = fixture.review().expect("unit review");
    assert_eq!(review.outcome, AssessmentOutcome::Refuted);
    let unit_check = review
        .assessment
        .as_ref()
        .unwrap()
        .checks
        .iter()
        .find(|check| check.id == "soak_seconds.unit")
        .expect("unit check");
    assert_eq!(unit_check.status, CheckStatus::Refuted);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b.starts_with("soak_seconds.unit: "))
    );

    let mut fixture = Fixture::new();
    fixture.evidence.metrics.remove("restore_ms");
    let review = fixture.review().expect("missing metric review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b.starts_with("restore_ms.unit: missing metric"))
    );
    assert!(
        review
            .blockers
            .iter()
            .any(|b| b.starts_with("restore_ms.bound: missing metric/bound"))
    );

    let mut fixture = Fixture::new();
    fixture.evidence.bounds.remove("durable_payload_bps");
    let review = fixture.review().expect("missing bound review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    let bound_check = review
        .assessment
        .as_ref()
        .unwrap()
        .checks
        .iter()
        .find(|check| check.id == "durable_payload_bps.bound")
        .expect("missing bound check");
    assert_eq!(bound_check.status, CheckStatus::Missing);

    let mut fixture = Fixture::new();
    fixture
        .evidence
        .modes
        .retain(|mode| *mode != RunMode::BackupRestore);
    let review = fixture.review().expect("missing mode review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    let mode_check = review
        .assessment
        .as_ref()
        .unwrap()
        .checks
        .iter()
        .find(|check| check.id == "modes")
        .expect("modes check");
    assert_eq!(mode_check.status, CheckStatus::Missing);
    assert!(mode_check.detail.contains("backup_restore"));

    let mut fixture = Fixture::new();
    fixture
        .evidence
        .safety
        .retain(|check| check.name != "upgrade");
    let review = fixture.review().expect("missing safety review");
    assert_eq!(review.outcome, AssessmentOutcome::Incomplete);
    let safety_check = review
        .assessment
        .as_ref()
        .unwrap()
        .checks
        .iter()
        .find(|check| check.id == "safety")
        .expect("safety check");
    assert_eq!(safety_check.status, CheckStatus::Missing);
    assert!(safety_check.detail.contains("upgrade"));
}
