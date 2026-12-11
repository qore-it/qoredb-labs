use super::*;

#[test]
fn matching_shorter_runs_are_not_a_valid_comparison() {
    let output = gate(&report(vec![
        arm(Lane::Inline, 29, Some(100_000), 0, 100),
        arm(Lane::Separate, 29, Some(50_000), 0, 100),
    ]));
    assert_eq!(output.disposition, Disposition::KeepIncumbent);
    let pair = &output.pairs[0];
    assert_eq!(pair.status, PairStatus::BothInadmissible);
    assert!(pair.separate.as_ref().unwrap().deficits[0].contains("below the 30 offered writes"));
}

#[test]
fn impossible_progress_and_unbudgeted_cadence_are_rejected() {
    let output = candidate(|cell| cell.audit.peak_lag = INITIAL - 1);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    assert!(output.pairs[0].separate.as_ref().unwrap().deficits[0].contains("initial debt"));
    let output = candidate(|cell| cell.audit.pages = cell.audit.audited_through + 1);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    assert!(
        output.pairs[0].separate.as_ref().unwrap().deficits[0].contains("nonempty audit pages")
    );

    let mut study = report(vec![inline_cell(), separate_cell()]);
    study.config.audit_interval_us = 0;
    let error = evaluate(study, limits(), "d".into()).unwrap_err();
    assert!(error.to_string().contains("audit_interval_us"));
}

#[test]
fn a_declared_matrix_cannot_omit_a_whole_pair() {
    let mut study = report(vec![inline_cell(), separate_cell()]);
    study.config.repeats = Some(1);
    study.config.input_digest = Some(inline_cell().input_digest);
    let output = gate(&study);
    assert_eq!(output.pairs[0].status, PairStatus::SubstantiveGain);
    assert_eq!(output.status, Decision::Inconclusive);
    assert!(output.diagnostics[0].contains("requires 2 mode/repeat pairs, found 1"));

    let mut inline = inline_cell();
    inline.recovery_mode = RecoveryMode::AllocatorSnapshot;
    let mut separate = separate_cell();
    separate.recovery_mode = RecoveryMode::AllocatorSnapshot;
    study.cells.extend([inline, separate]);
    assert_eq!(gate(&study).status, Decision::SubstantiveImprovement);

    study.cells[3].input_digest = "b".repeat(64);
    let error = evaluate(study, limits(), "d".into()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("differs from config.input_digest")
    );
}

#[test]
fn repeat_labels_do_not_admit_duplicates_with_different_inputs() {
    let mut copy = inline_cell();
    copy.input_digest = "b".repeat(64);
    let error = evaluate(
        report(vec![inline_cell(), separate_cell(), copy]),
        limits(),
        "d".into(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("duplicate cell row"));
}

#[test]
fn oversized_reports_refuse_before_json_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("oversized.json");
    fs::File::create(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let output = run_with_limits(path.to_str().unwrap());
    assert_eq!(output.status.code(), Some(1));
    let verdict: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(verdict["error"].as_str().unwrap().contains("8 MiB"));
}

fn observed_age(cell: &mut Cell, peak_ns: u64) {
    let debt = cell.final_head - cell.audit.audited_through;
    cell.audit.debt_age = Some(audit_gate::types::DebtAge {
        oldest_unverified_age_ns: NullableU64((debt > 0).then_some(50_000_000)),
        oldest_unverified_sequence: NullableU64(
            (debt > 0).then_some(cell.audit.audited_through + 1),
        ),
        peak_sampled_oldest_ns: peak_ns,
        samples: cell.completed_ops + 2,
        max_sample_gap_ns: 20_000_000,
        window_end_ns: 5_000_000_000,
    });
}

#[test]
fn caught_up_at_the_end_does_not_hide_sampled_old_debt() {
    let mut inline = inline_cell();
    let mut separate = separate_cell();
    observed_age(&mut inline, 800_000_000);
    observed_age(&mut separate, 2_000_000_001);
    let mut study = report(vec![inline, separate]);
    let bounded = Limits {
        max_sampled_debt_age_ms: Some(2000),
        ..limits()
    };
    let refused = gate_with(&study, bounded);
    let arm = refused.pairs[0].separate.as_ref().unwrap();
    assert_eq!(refused.status, Decision::Refuted);
    assert_eq!(arm.debt, Some(0));
    assert!(arm.deficits[0].contains("exceeds operator bound 2000 ms"));
    study.cells[1]
        .audit
        .debt_age
        .as_mut()
        .unwrap()
        .peak_sampled_oldest_ns = 2_000_000_000;
    assert_eq!(
        gate_with(&study, bounded).status,
        Decision::SubstantiveImprovement
    );
}

#[test]
fn age_bound_requires_complete_comparable_samples() {
    let mut inline = inline_cell();
    let mut separate = separate_cell();
    observed_age(&mut inline, 150_000_000);
    let bounded = Limits {
        max_sampled_debt_age_ms: Some(2000),
        ..limits()
    };
    let output = gate_with(&report(vec![inline.clone(), separate.clone()]), bounded);
    assert_eq!(output.status, Decision::Inconclusive);
    assert!(
        output.pairs[0].separate.as_ref().unwrap().reasons[0]
            .contains("audit.debt_age is required")
    );
    observed_age(&mut separate, 150_000_000);
    separate.audit.debt_age.as_mut().unwrap().samples -= 1;
    let output = gate_with(&report(vec![inline, separate]), bounded);
    assert_eq!(output.status, Decision::Inconclusive);
    assert!(output.pairs[0].separate.as_ref().unwrap().reasons[0].contains("require at least 122"));
}

#[test]
fn oldest_age_must_name_the_first_unverified_sequence() {
    let mut inline = arm(Lane::Inline, 30, Some(100_000), 3, 100);
    let mut separate = arm(Lane::Separate, 30, Some(80_000), 3, 100);
    observed_age(&mut inline, 200_000_000);
    observed_age(&mut separate, 200_000_000);
    let age = separate.audit.debt_age.as_mut().unwrap();
    age.oldest_unverified_sequence = NullableU64(Some(129));
    age.oldest_unverified_age_ns = NullableU64(Some(300_000_000));
    let output = gate(&report(vec![inline, separate]));
    let reasons = &output.pairs[0].separate.as_ref().unwrap().deficits;
    assert_eq!(output.status, Decision::Refuted);
    assert!(
        reasons
            .iter()
            .any(|why| why.contains("disagrees with debt"))
    );
    assert!(
        reasons
            .iter()
            .any(|why| why.contains("exceeds the declared sampled peak"))
    );
}
