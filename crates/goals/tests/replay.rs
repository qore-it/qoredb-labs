mod replay_support;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::replay::{
    REPLAY_ANSWERS_SCHEMA, REPLAY_MAX_INPUT_BYTES, ReplayAnswer, ReplayAnswers, verify_replay,
};
use qoredb_goals::{AssessmentOutcome, TaskKey, evaluate, research_profile};

use replay_support::{answers_bytes, context, context_bytes, expect_error, reference_bytes};

#[test]
fn exact_labels_are_computed_and_missing_or_null_answers_are_rejected() {
    let reference = reference_bytes(&[
        ("case-1", "input-1", "alpha"),
        ("case-2", "input-2", "beta"),
        ("case-3", "input-3", "gamma"),
        ("case-4", "input-4", "delta"),
    ]);
    let answers = answers_bytes(
        "run-1",
        &[
            ("case-1", Some("alpha")),
            ("case-2", Some("Alpha")),
            ("case-3", None),
            // case-4 is omitted entirely.
        ],
    );
    let ctx = context_bytes(&context("run-1", None, &reference, 100));

    let first = verify_replay(&reference, &answers, &ctx).unwrap();
    assert_eq!(first.report.case_count, 4);
    assert_eq!(first.report.accepted, 1);
    assert_eq!(first.report.rejected, 3);
    assert_eq!(first.report.missing_answers, 2);
    assert_eq!(first.report.case_digests.len(), 4);
    assert_eq!(first.report.oracle_digest, sha256_hex(&reference));
    assert_eq!(first.report.answers_digest, sha256_hex(&answers));
    assert_eq!(first.report.context_digest, sha256_hex(&ctx));
    assert_eq!(first.report.snapshot_digest, first.report.cases_digest);
    assert_eq!(first.evidence.dataset.digest, first.report.oracle_digest);
    assert_eq!(first.evidence.outcomes.attempted, 4);
    assert_eq!(first.evidence.outcomes.accepted, 1);
    assert_eq!(first.evidence.outcomes.refused, 3);
    assert_eq!(first.evidence.outcomes.independently_accepted, 1);
    assert_eq!(first.evidence.labels.len(), 4);
    assert_eq!(first.evidence.holdout.case_digests.len(), 4);
    assert_eq!(
        first
            .evidence
            .labels
            .iter()
            .map(|label| label.label.as_str())
            .collect::<Vec<_>>(),
        ["accepted", "rejected", "rejected", "rejected"]
    );

    for value in [
        serde_json::to_string(&first.evidence).unwrap(),
        serde_json::to_string(&first.report).unwrap(),
    ] {
        for secret in [
            "alpha",
            "beta",
            "gamma",
            "delta",
            "input-1",
            "expected_answer",
        ] {
            assert!(!value.contains(secret), "artifact leaked {secret}");
        }
        assert!(!value.contains("\"answer\""));
        assert!(!value.contains("\"input\""));
    }

    let second = verify_replay(&reference, &answers, &ctx).unwrap();
    assert_eq!(first.report.case_digests, second.report.case_digests);
    assert_eq!(first.report.cases_digest, second.report.cases_digest);
    assert_eq!(
        first.evidence.holdout.snapshot_digest,
        second.evidence.holdout.snapshot_digest
    );
}

#[test]
fn case_identity_is_the_input_hash_not_the_case_id_or_answer() {
    let original = reference_bytes(&[("case-original", "What is 2 + 2?", "4")]);
    let rekeyed = reference_bytes(&[("renamed-case", "What is 2 + 2?", "four")]);
    let original_ctx = context_bytes(&context("run-1", None, &original, 100));
    let rekeyed_ctx = context_bytes(&context("run-1", None, &rekeyed, 100));

    let first = verify_replay(
        &original,
        &answers_bytes("run-1", &[("case-original", Some("4"))]),
        &original_ctx,
    )
    .unwrap();
    let second = verify_replay(
        &rekeyed,
        &answers_bytes("run-1", &[("renamed-case", Some("four"))]),
        &rekeyed_ctx,
    )
    .unwrap();

    assert_eq!(first.report.accepted, 1);
    assert_eq!(second.report.accepted, 1);
    assert_eq!(first.report.case_digests, second.report.case_digests);
    assert_eq!(first.report.snapshot_digest, second.report.snapshot_digest);

    let input_digest = sha256_hex(b"What is 2 + 2?");
    assert_eq!(first.report.case_digests[0], input_digest);
    assert_ne!(first.report.case_digests[0], sha256_hex(b"4"));
    assert_ne!(first.report.case_digests[0], sha256_hex(b"four"));
    assert_ne!(first.report.oracle_digest, second.report.oracle_digest);

    for value in [
        serde_json::to_string(&first.evidence).unwrap(),
        serde_json::to_string(&first.report).unwrap(),
    ] {
        assert!(!value.contains("What is 2 + 2?"));
        assert!(!value.contains("four"));
    }
}

#[test]
fn v1_reference_schema_is_refused() {
    let reference = reference_bytes(&[("case-1", "input-1", "alpha")]);
    let mut value: serde_json::Value = serde_json::from_slice(&reference).unwrap();
    value["schema"] = serde_json::json!("qoredb-goals/replay-reference/v1");
    let old = serde_json::to_vec(&value).unwrap();
    let ctx = context_bytes(&context("run-1", None, &old, 100));
    expect_error(
        verify_replay(
            &old,
            &answers_bytes("run-1", &[("case-1", Some("alpha"))]),
            &ctx,
        ),
        "reference schema",
    );
}

#[test]
fn duplicate_input_digests_are_rejected_under_different_case_ids() {
    let reference = reference_bytes(&[
        ("case-1", "the same exact input", "alpha"),
        ("case-2", "the same exact input", "beta"),
    ]);
    let ctx = context_bytes(&context("run-1", None, &reference, 100));
    expect_error(
        verify_replay(
            &reference,
            &answers_bytes(
                "run-1",
                &[("case-1", Some("alpha")), ("case-2", Some("beta"))],
            ),
            &ctx,
        ),
        "duplicate input digest",
    );
}

#[test]
fn unknown_and_duplicate_case_ids_fail() {
    let reference = reference_bytes(&[
        ("case-1", "input-1", "alpha"),
        ("case-2", "input-2", "beta"),
    ]);
    let ctx = context_bytes(&context("run-1", None, &reference, 100));

    expect_error(
        verify_replay(
            &reference,
            &answers_bytes("run-1", &[("case-9", Some("alpha"))]),
            &ctx,
        ),
        "unknown case id",
    );
    expect_error(
        verify_replay(
            &reference,
            &answers_bytes(
                "run-1",
                &[("case-1", Some("alpha")), ("case-1", Some("alpha"))],
            ),
            &ctx,
        ),
        "duplicate case id",
    );

    let duplicate_reference = reference_bytes(&[
        ("case-1", "input-1", "alpha"),
        ("case-1", "input-2", "beta"),
    ]);
    let duplicate_ctx = context_bytes(&context("run-1", None, &duplicate_reference, 100));
    expect_error(
        verify_replay(
            &duplicate_reference,
            &answers_bytes("run-1", &[("case-1", Some("alpha"))]),
            &duplicate_ctx,
        ),
        "duplicate case id",
    );

    let wide_id = "y".repeat(200);
    let wide_reference = reference_bytes(&[(wide_id.as_str(), "wide-input", "alpha")]);
    let wide_ctx = context_bytes(&context("run-1", None, &wide_reference, 100));
    assert!(
        verify_replay(
            &wide_reference,
            &answers_bytes("run-1", &[(wide_id.as_str(), Some("alpha"))]),
            &wide_ctx,
        )
        .is_ok()
    );

    let long_id = "x".repeat(300);
    let long_reference = reference_bytes(&[(long_id.as_str(), "long-input", "alpha")]);
    let long_ctx = context_bytes(&context("run-1", None, &long_reference, 100));
    expect_error(
        verify_replay(
            &long_reference,
            &answers_bytes("run-1", &[(long_id.as_str(), Some("alpha"))]),
            &long_ctx,
        ),
        "case id exceeds",
    );
}

#[test]
fn per_case_input_bound_is_enforced() {
    let input = "z".repeat(REPLAY_MAX_INPUT_BYTES + 1);
    let reference = reference_bytes(&[("case-1", input.as_str(), "alpha")]);
    let ctx = context_bytes(&context("run-1", None, &reference, 100));
    expect_error(
        verify_replay(
            &reference,
            &answers_bytes("run-1", &[("case-1", Some("alpha"))]),
            &ctx,
        ),
        "case input exceeds",
    );
}

#[test]
fn answers_cannot_supply_labels_cost_or_eligibility() {
    let reference = reference_bytes(&[("case-1", "input-1", "alpha")]);
    let ctx = context_bytes(&context("run-1", None, &reference, 100));
    let valid = serde_json::to_value(ReplayAnswers {
        schema: REPLAY_ANSWERS_SCHEMA.into(),
        run_id: "run-1".into(),
        answers: vec![ReplayAnswer {
            case_id: "case-1".into(),
            answer: Some("alpha".into()),
        }],
    })
    .unwrap();

    for field in ["label", "cost_micro_usd", "eligible"] {
        let mut tampered = valid.clone();
        let value = if field == "cost_micro_usd" {
            serde_json::json!(0)
        } else {
            serde_json::json!(true)
        };
        tampered
            .as_object_mut()
            .unwrap()
            .insert(field.into(), value);
        let bytes = serde_json::to_vec(&tampered).unwrap();
        expect_error(verify_replay(&reference, &bytes, &ctx), "unknown field");
    }

    let mut per_case = valid;
    per_case["answers"][0]
        .as_object_mut()
        .unwrap()
        .insert("label".into(), serde_json::json!("accepted"));
    expect_error(
        verify_replay(&reference, &serde_json::to_vec(&per_case).unwrap(), &ctx),
        "unknown field",
    );
}

#[test]
fn forged_or_stale_context_is_refused() {
    let reference = reference_bytes(&[("case-1", "input-1", "alpha")]);
    let answers = answers_bytes("run-1", &[("case-1", Some("alpha"))]);
    let good = context("run-1", None, &reference, 100);
    assert!(verify_replay(&reference, &answers, &context_bytes(&good)).is_ok());

    let mut stale = good.clone();
    stale.reference_digest = "0".repeat(64);
    expect_error(
        verify_replay(&reference, &answers, &context_bytes(&stale)),
        "reference_digest",
    );

    let mut unreviewed = good.clone();
    unreviewed.reviewed = false;
    expect_error(
        verify_replay(&reference, &answers, &context_bytes(&unreviewed)),
        "reviewed",
    );

    let mut wrong_task = good.clone();
    wrong_task.task = TaskKey::new("research.other", "exact-answer");
    expect_error(
        verify_replay(&reference, &answers, &context_bytes(&wrong_task)),
        "task",
    );

    let mut wrong_oracle = good.clone();
    wrong_oracle.oracle.name = "other-oracle".into();
    expect_error(
        verify_replay(&reference, &answers, &context_bytes(&wrong_oracle)),
        "oracle",
    );

    let mut wrong_run = good;
    wrong_run.run_id = "run-2".into();
    expect_error(
        verify_replay(&reference, &answers, &context_bytes(&wrong_run)),
        "run_id",
    );

    expect_error(verify_replay(&reference, &answers, b""), "strictly-typed");
}

#[test]
fn a_replay_with_no_accepted_answer_is_refuted_by_the_research_gate() {
    let reference = reference_bytes(&[
        ("case-1", "input-1", "alpha"),
        ("case-2", "input-2", "beta"),
    ]);
    let ctx = context_bytes(&context("run-empty", None, &reference, 100));
    let verification = verify_replay(&reference, &answers_bytes("run-empty", &[]), &ctx).unwrap();
    assert_eq!(verification.report.accepted, 0);
    assert_eq!(verification.report.rejected, 2);
    assert_eq!(verification.report.missing_answers, 2);
    assert!(verification.evidence.label_audit_issues().is_empty());

    let assessment = evaluate(&research_profile().gate, &verification.evidence).unwrap();
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
}
