use std::fs;

use serde_json::json;

use crate::coupled::fixture::{audit, load_cases, load_prior};
use crate::coupled::solver;
use crate::coupled::types::CaseSpec;
use crate::coupled::verify::verify;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/coupled/f1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("fixture")
}

fn prior(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/operational/f1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("prior")
}

fn reasoning_prior() -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/reasoning/f4/cases.json",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("reasoning prior")
}

fn cases() -> Vec<CaseSpec> {
    load_cases(&fixture("cases.json")).expect("cases").cases
}

fn case(id: &str) -> CaseSpec {
    cases()
        .into_iter()
        .find(|case| case.case_id == id)
        .expect("case")
}

#[test]
fn coupled_optimum_and_cross_resource_coupling() {
    let case = case("cp-t1");
    let jobs = solver::jobs(&case.jobs).expect("jobs");
    let optimum = solver::optimal_weight(&jobs, case.crew_capacity, &case.required_resources)
        .expect("optimum");
    assert_eq!(optimum, 43);
    let best =
        solver::best_subset(&jobs, case.crew_capacity, &case.required_resources).expect("best");
    assert_eq!(
        solver::verify_subset(&jobs, case.crew_capacity, &case.required_resources, &best),
        Ok(43)
    );
    // The formerly best independent per-resource selection violates the shared
    // crew budget and the B group.
    let independent = vec![
        "J1".to_string(),
        "J2".to_string(),
        "J3".to_string(),
        "J4".to_string(),
        "J6".to_string(),
    ];
    assert!(
        solver::verify_subset(
            &jobs,
            case.crew_capacity,
            &case.required_resources,
            &independent
        )
        .is_err()
    );
    // J4 needs J2; J1+J3 exceed crew capacity 3.
    assert!(
        solver::verify_subset(
            &jobs,
            case.crew_capacity,
            &case.required_resources,
            &["J4".to_string()]
        )
        .is_err()
    );
    assert!(
        solver::verify_subset(
            &jobs,
            case.crew_capacity,
            &case.required_resources,
            &["J1".to_string(), "J3".to_string()]
        )
        .is_err()
    );
}

#[test]
fn prerequisite_cycle_and_duplicate_resources_are_refused() {
    let mut cyclic = vec![
        json!({"id":"A","resources":["R1"],"start":0,"end":1,"weight":1,"crew":1,"requires":["B"]}),
        json!({"id":"B","resources":["R1"],"start":2,"end":3,"weight":1,"crew":1,"requires":["A"]}),
    ];
    assert!(solver::jobs(&cyclic).is_err());
    cyclic.pop();
    assert!(solver::jobs(&cyclic).is_err());
    assert!(
        solver::jobs(&[
            json!({"id":"A","resources":["R1","R1"],"start":0,"end":1,"weight":1,"crew":1})
        ])
        .is_err()
    );
}

#[test]
fn subset_verification_accepts_optima_and_rejects_suboptimal() {
    let cases = cases();
    let case = cases
        .iter()
        .find(|case| case.case_id == "cp-h1")
        .expect("case");
    let jobs = solver::jobs(&case.jobs).expect("jobs");
    let optimum = solver::optimal_weight(&jobs, case.crew_capacity, &case.required_resources)
        .expect("optimum");
    let best =
        solver::best_subset(&jobs, case.crew_capacity, &case.required_resources).expect("best");
    let answer = json!([{"case_id": case.case_id, "answer": {"kind":"subset","ids":best}}]);
    let envelope = serde_json::to_vec(&json!({
        "schema": "qoredb-coupled/answers/v1",
        "run_id": "r8-test",
        "answers": answer,
    }))
    .unwrap();
    let report = verify(&envelope, std::slice::from_ref(case)).expect("verify");
    assert_eq!(report.accepted, 1, "{:?}", report.cases);
    let _ = optimum;

    let wrong = json!([{"case_id": case.case_id, "answer": {"kind":"subset","ids":["J1"]}}]);
    let envelope = serde_json::to_vec(&json!({
        "schema": "qoredb-coupled/answers/v1",
        "run_id": "r8-test",
        "answers": wrong,
    }))
    .unwrap();
    let report = verify(&envelope, std::slice::from_ref(case)).expect("verify");
    assert_eq!(report.semantic, 1);
}

#[test]
fn fixture_audit_and_prior_overlap() {
    let cases = cases();
    let mut prior_cases = load_prior(&prior("cases.json")).expect("operational");
    prior_cases.extend(load_prior(&reasoning_prior()).expect("reasoning"));
    let checks = audit(&cases, &prior_cases).expect("audit");
    assert!(
        checks.iter().all(|check| check.passed),
        "{:?}",
        checks
            .iter()
            .filter(|check| !check.passed)
            .collect::<Vec<_>>()
    );
    assert!(
        cases
            .iter()
            .all(|case| case.split == super::types::Split::Train
                || case.split == super::types::Split::Holdout)
    );
    assert!(cases.iter().all(|case| case.domain == "scheduling"));
}
