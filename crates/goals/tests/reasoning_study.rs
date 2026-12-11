use std::fs;

use qoredb_goals::reasoning::fixture::{audit, load_cases, load_prior_cases, load_typed};
use qoredb_goals::reasoning::types::Label;
use qoredb_goals::reasoning::verify::verify;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/reasoning/f3/{name}",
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

#[test]
fn f3_fixtures_pass_audit_and_prior_overlap() {
    let cases = load_cases(&fixture("cases.json")).expect("cases");
    let typed = load_typed(&fixture("typed-answers.json")).expect("typed");
    let mut prior_cases = load_prior_cases(&prior("cases.json")).expect("f1");
    prior_cases.extend(load_prior_cases(&prior("f2/cases.json")).expect("f2"));
    let checks = audit(&cases.cases, &typed, &prior_cases).expect("audit");
    assert!(
        checks.iter().all(|check| check.passed),
        "{:?}",
        checks
            .iter()
            .filter(|check| !check.passed)
            .collect::<Vec<_>>()
    );
}

#[test]
fn representation_order_is_accepted_and_wrong_value_is_semantic() {
    let cases = load_cases(&fixture("cases.json")).expect("cases");
    let typed = load_typed(&fixture("typed-answers.json")).expect("typed");
    let mut answers = Vec::new();
    for case in &typed.cases {
        let mut value = serde_json::to_value(&case.answer).expect("value");
        if let Some(ids) = value.get_mut("ids").and_then(|ids| ids.as_array_mut()) {
            ids.reverse();
        }
        if let Some(spans) = value
            .get_mut("spans")
            .and_then(|spans| spans.as_array_mut())
        {
            spans.reverse();
        }
        answers.push(serde_json::json!({"answer": value, "case_id": case.case_id}));
    }
    let envelope = serde_json::to_vec(&serde_json::json!({
        "schema": "qoredb-reasoning/answers/v1",
        "run_id": "r3-check",
        "answers": answers,
    }))
    .unwrap();
    let report = verify(&envelope, &typed, &cases.cases).expect("verify");
    assert_eq!(report.accepted as usize, cases.cases.len());
    assert_eq!(report.semantic, 0);

    let mut wrong = Vec::new();
    for case in &typed.cases {
        let mut value = serde_json::to_value(&case.answer).expect("value");
        if value.get("value").is_some_and(|value| value.is_string()) {
            value["value"] = serde_json::json!("wrong-token");
        }
        wrong.push(serde_json::json!({"answer": value, "case_id": case.case_id}));
    }
    let envelope = serde_json::to_vec(&serde_json::json!({
        "schema": "qoredb-reasoning/answers/v1",
        "run_id": "r3-check",
        "answers": wrong,
    }))
    .unwrap();
    let report = verify(&envelope, &typed, &cases.cases).expect("verify");
    assert!(report.semantic > 0);
    assert_eq!(
        report
            .cases
            .iter()
            .filter(|case| case.label == Label::Semantic)
            .count() as u64,
        report.semantic
    );
}
