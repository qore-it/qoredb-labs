mod support;

use qoredb_goals::{
    AssessmentOutcome, CheckStatus, ColdState, Evidence, LabelSource, Nomination, RunMode,
    SourceKind, evaluate, qoredb_gate,
};

fn check_status(evidence: &Evidence, id: &str) -> CheckStatus {
    let assessment = evaluate(&qoredb_gate(), evidence).expect("gate");
    assessment
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("missing check {id}"))
        .status
        .clone()
}

#[test]
fn complete_10tb_campaign_is_accepted() {
    let evidence = support::evidence(
        "run-complete",
        None,
        "holdout-snapshot-0",
        &["case-a", "case-b"],
        0.80,
    );
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::EligibleForReview);
    assert_eq!(
        assessment.missing,
        0,
        "failures: {:#?}",
        assessment.failures().collect::<Vec<_>>()
    );
    assert_eq!(
        assessment.refuted,
        0,
        "failures: {:#?}",
        assessment.failures().collect::<Vec<_>>()
    );
    assert!(assessment.eligible_for_review());
    assert!(
        assessment
            .checks
            .iter()
            .any(|check| check.id == "logical_floor_10tb")
    );
}

#[test]
fn small_synthetic_screen_cannot_be_accepted() {
    let mut evidence =
        support::evidence("run-screen", None, "holdout-screen", &["screen-case"], 0.99);
    evidence.dataset.source_kind = SourceKind::SyntheticScreen;
    evidence.dataset.logical_retained_bytes = 1_000_000_000;
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
    assert!(!assessment.eligible_for_review());
    assert_eq!(
        check_status(&evidence, "source_not_synthetic_screen"),
        CheckStatus::Refuted
    );
    assert_eq!(
        check_status(&evidence, "logical_floor_10tb"),
        CheckStatus::Refuted
    );
}

#[test]
fn absent_metrics_and_bounds_are_missing_not_refuted() {
    let mut evidence = support::evidence(
        "run-incomplete",
        None,
        "holdout-incomplete",
        &["case-a"],
        0.80,
    );
    evidence.metrics.remove("latency_p99_ms");
    evidence.bounds.remove("recovery_seconds");
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Incomplete);
    assert!(assessment.missing > 0);
    assert_eq!(
        check_status(&evidence, "metric_unit_latency_p99_ms"),
        CheckStatus::Missing
    );
    assert_eq!(
        check_status(&evidence, "slo_bounds_upper"),
        CheckStatus::Missing
    );
}

#[test]
fn contradictory_evidence_is_refuted() {
    let mut evidence = support::evidence(
        "run-contradictory",
        None,
        "holdout-contradictory",
        &["case-a"],
        0.80,
    );
    evidence.dataset.read_only = false;
    evidence.environment.fs_sync = false;
    evidence.integrity.restore_verified = false;
    evidence.outcomes.accepted = 200;
    evidence.safety[0].passed = false;
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
    assert_eq!(
        check_status(&evidence, "source_read_only"),
        CheckStatus::Refuted
    );
    assert_eq!(
        check_status(&evidence, "filesystem_sync"),
        CheckStatus::Refuted
    );
    assert_eq!(
        check_status(&evidence, "backup_restore_verified"),
        CheckStatus::Refuted
    );
    assert_eq!(
        check_status(&evidence, "outcome_accounting"),
        CheckStatus::Refuted
    );
}

#[test]
fn model_or_unbound_labels_are_refuted() {
    let mut evidence = support::evidence(
        "run-forged",
        None,
        "holdout-forged",
        &["case-a", "case-b", "case-c"],
        0.90,
    );
    evidence.labels[0].source = LabelSource::Model;
    evidence.labels[1].observation_digest = "forged".into();
    evidence.labels.remove(2);
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
    let provenance = assessment
        .checks
        .iter()
        .find(|check| check.id == "label_provenance")
        .expect("provenance check");
    assert_eq!(provenance.status, CheckStatus::Refuted);
    assert!(
        provenance.detail.contains("not runner") || provenance.detail.contains("label digest"),
        "detail: {}",
        provenance.detail
    );
}

#[test]
fn warm_microbenchmark_and_short_run_are_refuted() {
    let mut evidence = support::evidence("run-warm", None, "holdout-warm", &["case-a"], 0.99);
    evidence.environment.cold_state = ColdState::Warm;
    evidence
        .modes
        .retain(|mode| *mode != RunMode::BackupRestore);
    evidence
        .metrics
        .get_mut("run_duration_seconds")
        .unwrap()
        .value = 60.0;
    let assessment = evaluate(&qoredb_gate(), &evidence).expect("gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
    assert_eq!(
        check_status(&evidence, "cold_or_mixed_state"),
        CheckStatus::Refuted
    );
    assert_eq!(
        check_status(&evidence, "run_duration"),
        CheckStatus::Refuted
    );
    assert_eq!(check_status(&evidence, "run_modes"), CheckStatus::Missing);
}

#[test]
fn a_nomination_cannot_carry_outcome_fields() {
    let valid = serde_json::to_value(support::nomination_for(
        "n-valid",
        &["train-a"],
        &["holdout-a"],
        &[],
    ))
    .unwrap();
    serde_json::from_value::<Nomination>(valid).expect("valid nomination parses");

    let mut forged = serde_json::to_value(support::nomination_for(
        "n-forged",
        &["train-a"],
        &["holdout-a"],
        &[],
    ))
    .unwrap();
    forged
        .as_object_mut()
        .unwrap()
        .insert("accepted_outcomes".into(), serde_json::json!(99));
    let error =
        serde_json::from_value::<Nomination>(forged).expect_err("outcome field must be rejected");
    assert!(error.to_string().contains("unknown field"), "{error}");
}
