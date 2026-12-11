use std::fs;

use serde_json::json;

use qoredb_goals::operational::fixture::{audit, load_cases, load_expected, load_prior};
use qoredb_goals::operational::scheduling;
use qoredb_goals::operational::types::CaseSpec;
use qoredb_goals::operational::verify::verify;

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

fn answer_for(
    case: &CaseSpec,
    expected: &qoredb_goals::operational::types::ExpectedFile,
) -> serde_json::Value {
    if case.domain == "import" {
        let want = expected
            .cases
            .iter()
            .find(|candidate| candidate.case_id == case.case_id)
            .expect("expected import case");
        let decisions: Vec<serde_json::Value> = want
            .decisions
            .iter()
            .map(|decision| {
                json!({"candidate_id": decision.candidate_id, "outcome": decision.outcome})
            })
            .collect();
        json!({"case_id": case.case_id, "answer": {"kind": "decision_matrix", "decisions": decisions}})
    } else {
        let jobs = scheduling::jobs(&case.candidates).expect("jobs");
        let ids = scheduling::best_subset(&jobs, &case.required_resources).expect("best subset");
        json!({"case_id": case.case_id, "answer": {"kind": "subset", "ids": ids}})
    }
}

fn envelope(answers: Vec<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema": "qoredb-operational/answers/v1",
        "run_id": "r7-test",
        "answers": answers,
    }))
    .unwrap()
}

#[test]
fn operational_fixtures_audit_and_executable_expectations() {
    let cases = load_cases(&fixture("cases.json")).expect("cases");
    let expected = load_expected(&fixture("expected.json")).expect("expected");
    let mut prior_cases = load_prior(&prior("cases.json")).expect("f1");
    prior_cases.extend(load_prior(&prior("f2/cases.json")).expect("f2"));
    let checks = audit(&cases.cases, &expected, &prior_cases).expect("audit");
    assert!(
        checks.iter().all(|check| check.passed),
        "{:?}",
        checks
            .iter()
            .filter(|check| !check.passed)
            .collect::<Vec<_>>()
    );
    let answers: Vec<serde_json::Value> = cases
        .cases
        .iter()
        .map(|case| answer_for(case, &expected))
        .collect();
    let report = verify(&envelope(answers), &cases.cases, &expected).expect("verify");
    assert_eq!(report.accepted as usize, cases.cases.len());
    assert_eq!(report.semantic, 0);
}

#[test]
fn representation_order_is_ignored_and_wrong_outcome_is_semantic() {
    let cases = load_cases(&fixture("cases.json")).expect("cases");
    let expected = load_expected(&fixture("expected.json")).expect("expected");
    let case = cases
        .cases
        .iter()
        .find(|case| case.case_id == "op-imp-h1")
        .expect("case");
    let mut answer = answer_for(case, &expected);
    answer["answer"]["decisions"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let report = verify(
        &envelope(vec![answer]),
        std::slice::from_ref(case),
        &expected,
    )
    .expect("verify");
    assert_eq!(report.accepted, 1);

    let mut wrong = answer_for(case, &expected);
    wrong["answer"]["decisions"][0]["outcome"] = json!("manifest_changed");
    let report = verify(
        &envelope(vec![wrong]),
        std::slice::from_ref(case),
        &expected,
    )
    .expect("verify");
    assert_eq!(report.semantic, 1);
}
