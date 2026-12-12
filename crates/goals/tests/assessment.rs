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
fn complete_multi_pb_declarations_are_eligible_for_review() {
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
            .any(|check| check.id == "logical_floor_multi_pb")
    );
}

#[test]
fn multiple_decimal_petabytes_is_a_floor_not_a_size_class_or_ceiling() {
    let floor = 2_000_000_000_000_000;
    assert_eq!(qoredb_goals::FLOOR_LOGICAL_RETAINED_BYTES, floor);
    for bytes in [
        10_000_000_000_000,
        1_000_000_000_000_000,
        floor - 1,
        floor,
        5 * floor,
    ] {
        let mut evidence = support::evidence("size", None, "snapshot", &["case"], 0.8);
        evidence.dataset.logical_retained_bytes = bytes;
        support::bind_reports(&mut evidence);
        let assessment = evaluate(&qoredb_gate(), &evidence).unwrap();
        assert_eq!(assessment.eligible_for_review(), bytes >= floor);
        if bytes < floor {
            assert_eq!(assessment.refuted, 1);
            assert_eq!(
                assessment.failures().next().unwrap().id,
                "logical_floor_multi_pb"
            );
        }
    }
}

#[test]
fn size_without_the_joint_history_and_every_goal_is_incomplete() {
    let complete = support::evidence("joint", None, "snapshot", &["case"], 0.8);
    let mut names: Vec<_> = (1..=9).map(|i| format!("G{i:02}")).collect();
    names.push("whole_domain_history".into());
    for name in names {
        let mut partial = complete.clone();
        let reports = &mut partial.verification.as_mut().unwrap().reports;
        reports.retain(|report| report.name != name);
        let assessment = evaluate(&qoredb_gate(), &partial).unwrap();
        assert_eq!(assessment.outcome, AssessmentOutcome::Incomplete, "{name}");
        assert_eq!(assessment.missing, 1);
        assert_eq!(assessment.failures().next().unwrap().id, name);

        let mut failed = complete.clone();
        let reports = &mut failed.verification.as_mut().unwrap().reports;
        reports.iter_mut().find(|r| r.name == name).unwrap().failed = 1;
        support::bind_reports(&mut failed);
        assert_eq!(check_status(&failed, &name), CheckStatus::Refuted);
    }
}

#[test]
fn unchecked_failed_and_impossible_case_counts_are_distinct() {
    for (planned, checked, failed, expected) in [
        (2, 1, 0, CheckStatus::Missing),
        (2, 1, 1, CheckStatus::Refuted),
        (2, 0, 1, CheckStatus::Refuted),
        (0, 0, 0, CheckStatus::Refuted),
        (1, 2, 0, CheckStatus::Refuted),
    ] {
        let mut evidence = support::evidence("counts", None, "snap", &["c"], 0.8);
        let joint = &mut evidence.verification.as_mut().unwrap().reports[0];
        joint.planned = planned;
        joint.checked = checked;
        joint.failed = failed;
        support::bind_reports(&mut evidence);
        assert_eq!(check_status(&evidence, "whole_domain_history"), expected);
    }
}

#[test]
fn suite_splicing_relabeling_and_ambiguous_receipts_are_refused() {
    let base = support::evidence("base", None, "snap", &["case"], 0.8);
    let foreign = support::evidence("other", None, "snap", &["case"], 0.8);
    let mut spliced = base.clone();
    spliced.verification.as_mut().unwrap().reports[7] =
        foreign.verification.unwrap().reports[7].clone();
    for digest in foreign.integrity.artifact_digests {
        if !spliced.integrity.artifact_digests.contains(&digest) {
            spliced.integrity.artifact_digests.push(digest);
        }
    }
    assert_eq!(check_status(&spliced, "G07"), CheckStatus::Refuted);
    let mut changed = base.clone();
    changed.dataset.logical_retained_bytes += 1;
    assert_eq!(check_status(&changed, "G01"), CheckStatus::Refuted);
    let mut missing = base.clone();
    let digest = &missing.verification.as_ref().unwrap().reports[4].results_sha256;
    missing.integrity.artifact_digests.retain(|d| d != digest);
    assert_eq!(check_status(&missing, "G04"), CheckStatus::Refuted);
    let mut duplicate = base;
    let reports = &mut duplicate.verification.as_mut().unwrap().reports;
    reports.push(reports[3].clone());
    assert_eq!(check_status(&duplicate, "G03"), CheckStatus::Refuted);
}

#[test]
fn old_wire_shape_stays_readable_but_cannot_be_relabelled_as_product_evidence() {
    let mut old = support::evidence("old", None, "snap", &["case"], 0.8);
    old.task.task = "qoredb.10tb".into();
    old.verification = None;
    old.dataset.logical_retained_bytes = 10_000_000_000_000;
    let bytes = serde_json::to_vec(&old).unwrap();
    let mut loaded: Evidence = serde_json::from_slice(&bytes).unwrap();
    assert!(
        serde_json::to_value(&loaded)
            .unwrap()
            .get("verification")
            .is_none()
    );
    assert_eq!(serde_json::to_vec(&loaded).unwrap(), bytes);
    assert_eq!(
        evaluate(&qoredb_gate(), &loaded).unwrap().outcome,
        AssessmentOutcome::Refuted
    );
    loaded.task = support::task();
    loaded.dataset.logical_retained_bytes = 2_000_000_000_000_000;
    let assessment = evaluate(&qoredb_gate(), &loaded).unwrap();
    assert_eq!(assessment.outcome, AssessmentOutcome::Incomplete);
    assert_eq!(assessment.missing, 10);
}

#[test]
fn bandwidth_and_ongoing_audit_debt_are_bounded_not_just_reported() {
    let mut evidence = support::evidence("limits", None, "snap", &["case"], 0.8);
    evidence
        .metrics
        .get_mut("oldest_unverified_age_seconds")
        .unwrap()
        .value = 101.0;
    evidence
        .metrics
        .get_mut("ingest_accepted_bytes_s")
        .unwrap()
        .value = 9_999.0;
    evidence
        .accounting
        .charged
        .retain(|item| item != "transfer");
    evidence
        .safety
        .retain(|item| item.name != "atomic_visibility");
    evidence
        .safety
        .iter_mut()
        .find(|s| s.name == "history_continuity")
        .unwrap()
        .passed = false;
    for check in ["slo_bounds_lower", "slo_bounds_upper", "safety_checks"] {
        assert_eq!(check_status(&evidence, check), CheckStatus::Refuted);
    }
    assert_eq!(
        check_status(&evidence, "charged_costs"),
        CheckStatus::Missing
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
        check_status(&evidence, "logical_floor_multi_pb"),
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
