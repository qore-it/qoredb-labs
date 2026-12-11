use std::fs;

use serde_json::json;

use crate::operational::fixture::{audit, load_cases, load_expected, load_prior};
use crate::operational::report::compare;
use crate::operational::types::{
    AnswerEnvelope, CaseSpec, CaseVerdict, ExpectedFile, Label, Split, VerificationReport,
};
use crate::operational::verify::verify;
use crate::reasoning::types::{Phase, ReasoningReceipt};
use crate::retrieval_repeat::TokenUsage;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/operational/f1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("fixture")
}

fn prior(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/retrieval/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("prior")
}

fn cases() -> Vec<CaseSpec> {
    load_cases(&fixture("cases.json")).expect("cases").cases
}

fn expected() -> ExpectedFile {
    load_expected(&fixture("expected.json")).expect("expected")
}

fn envelope(answers: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&AnswerEnvelope {
        schema: crate::operational::types::ANSWERS_SCHEMA.into(),
        run_id: "r7-test".into(),
        answers: answers.as_array().expect("array").to_vec(),
    })
    .unwrap()
}

fn import_answers(case: &CaseSpec, reverse: bool) -> serde_json::Value {
    let expected = expected();
    let want = expected
        .cases
        .iter()
        .find(|candidate| candidate.case_id == case.case_id)
        .expect("expected case");
    let mut decisions: Vec<serde_json::Value> = want
        .decisions
        .iter()
        .map(|decision| json!({"candidate_id": decision.candidate_id, "outcome": decision.outcome}))
        .collect();
    if reverse {
        decisions.reverse();
    }
    json!([{"case_id": case.case_id, "answer": {"kind": "decision_matrix", "decisions": decisions}}])
}

#[test]
fn import_decision_matrix_accepts_correct_and_any_order() {
    let cases = cases();
    let case = cases
        .iter()
        .find(|case| case.case_id == "op-imp-t1")
        .expect("case");
    for reverse in [false, true] {
        let report = verify(
            &envelope(import_answers(case, reverse)),
            std::slice::from_ref(case),
            &expected(),
        )
        .expect("verify");
        assert_eq!(report.accepted, 1, "{:?}", report.cases);
    }
}

#[test]
fn import_wrong_outcome_is_semantic() {
    let cases = cases();
    let case = cases
        .iter()
        .find(|case| case.case_id == "op-imp-t1")
        .expect("case");
    let mut value = import_answers(case, false);
    value[0]["answer"]["decisions"][0]["outcome"] = json!("manifest_changed");
    let report = verify(&envelope(value), std::slice::from_ref(case), &expected()).expect("verify");
    assert_eq!(report.semantic, 1);
}

#[test]
fn import_coverage_is_rejected() {
    let cases = cases();
    let case = cases
        .iter()
        .find(|case| case.case_id == "op-imp-t1")
        .expect("case");
    let mut duplicate = import_answers(case, false);
    let decisions = duplicate[0]["answer"]["decisions"].as_array_mut().unwrap();
    decisions[3] = decisions[0].clone();
    let report = verify(
        &envelope(duplicate),
        std::slice::from_ref(case),
        &expected(),
    )
    .expect("verify");
    assert_eq!(report.duplicate, 1);

    let mut missing = import_answers(case, false);
    missing[0]["answer"]["decisions"]
        .as_array_mut()
        .unwrap()
        .pop();
    let report =
        verify(&envelope(missing), std::slice::from_ref(case), &expected()).expect("verify");
    assert_eq!(report.missing, 1);

    let mut unknown = import_answers(case, false);
    unknown[0]["answer"]["decisions"][0]["candidate_id"] = json!("Z");
    let report =
        verify(&envelope(unknown), std::slice::from_ref(case), &expected()).expect("verify");
    assert_eq!(report.unsupported, 1);
}

#[test]
fn scheduling_accepts_any_optimal_subset_and_rejects_suboptimal_or_conflicting() {
    let cases = cases();
    let case = cases
        .iter()
        .find(|case| case.case_id == "op-sch-t1")
        .expect("case");
    let optimal_a =
        json!([{"case_id": case.case_id, "answer": {"kind": "subset", "ids": ["J2", "J4", "J5"]}}]);
    let optimal_b = json!([{"case_id": case.case_id, "answer": {"kind": "subset", "ids": ["J1", "J3", "J4", "J5"]}}]);
    for value in [optimal_a, optimal_b] {
        let report =
            verify(&envelope(value), std::slice::from_ref(case), &expected()).expect("verify");
        assert_eq!(report.accepted, 1, "{:?}", report.cases);
    }
    let suboptimal =
        json!([{"case_id": case.case_id, "answer": {"kind": "subset", "ids": ["J1", "J4", "J5"]}}]);
    let report = verify(
        &envelope(suboptimal),
        std::slice::from_ref(case),
        &expected(),
    )
    .expect("verify");
    assert_eq!(report.semantic, 1);
    let conflict = json!([{"case_id": case.case_id, "answer": {"kind": "subset", "ids": ["J1", "J2", "J4", "J5"]}}]);
    let report =
        verify(&envelope(conflict), std::slice::from_ref(case), &expected()).expect("verify");
    assert_eq!(report.semantic, 1);
}

fn receipt(cap: u64, refused: bool) -> ReasoningReceipt {
    ReasoningReceipt {
        schema: "qoredb-operational/receipt/v1".into(),
        stage: "test".into(),
        phase: Phase::Single,
        run_id: "r7-test".into(),
        session: "ses_test".into(),
        agent: "reasoning-responder".into(),
        provider: "openrouter-white-bullet".into(),
        model: "deepseek/deepseek-v4.1-flash-1017".into(),
        variant: Some("low".into()),
        assistant_messages: 1,
        tool_steps: 0,
        prompt_sha256: "a".repeat(64),
        prompt_bytes: 1,
        answer_sha256: "b".repeat(64),
        answer_bytes: 1,
        finish: "stop".into(),
        tokens: TokenUsage {
            input: 1,
            output: 1,
            reasoning: 1,
            cache_read: 0,
            cache_write: 0,
        },
        cost_usd_reported: 0.001,
        wall_ms: 1,
        declared_output_cap: cap,
        config_sha256: "c".repeat(64),
        refused,
        refusal: refused.then(|| "refused".into()),
        raw_sha256: "d".repeat(64),
    }
}

fn accepted_report(cases: &[CaseSpec]) -> VerificationReport {
    VerificationReport {
        schema: "qoredb-operational/verification/v1".into(),
        run_id: "r7-test".into(),
        accepted: cases.len() as u64,
        semantic: 0,
        invalid: 0,
        missing: 0,
        duplicate: 0,
        unsupported: 0,
        cases: cases
            .iter()
            .map(|case| CaseVerdict {
                case_id: case.case_id.clone(),
                label: Label::Accepted,
                reason: None,
            })
            .collect(),
    }
}

#[test]
fn comparison_refuses_cap_or_refusal_mismatch() {
    let cases = cases();
    let report = accepted_report(&cases);
    let baseline = receipt(16384, false);
    let advisory = receipt(16384, false);
    let comparison = compare(&report, &report, &baseline, &advisory, &cases).expect("compare");
    assert_eq!(comparison.both, cases.len() as u64);
    assert!(comparison.same_cap_sum);
    assert!(compare(&report, &report, &baseline, &receipt(8192, false), &cases).is_err());
    assert!(compare(&report, &report, &baseline, &receipt(16384, true), &cases).is_err());
}

#[test]
fn fixture_audit_and_solver_are_consistent() {
    let cases = cases();
    let mut prior_cases = load_prior(&prior("cases.json")).expect("f1");
    prior_cases.extend(load_prior(&prior("f2/cases.json")).expect("f2"));
    let checks = audit(&cases, &expected(), &prior_cases).expect("audit");
    assert!(
        checks.iter().all(|check| check.passed),
        "{:?}",
        checks
            .iter()
            .filter(|check| !check.passed)
            .collect::<Vec<_>>()
    );
    let case = cases
        .iter()
        .find(|case| case.case_id == "op-sch-t2")
        .expect("case");
    let jobs = crate::operational::scheduling::jobs(&case.candidates).expect("jobs");
    let optimum = crate::operational::scheduling::optimal_weight(&jobs, &case.required_resources)
        .expect("optimum");
    assert!(optimum > 0);
    assert_eq!(
        case.split,
        Split::Train,
        "fixture split must remain explicit"
    );
}
