use std::fs;

use qoredb_goals::retrieval_pilot::{
    Arm, CaseFile, CorpusFile, DEFAULT_K, DEFAULT_SLOT_BYTES, DocUtility, OracleAnswers,
    OutcomeRow, Split, TrainingOutcomes, UtilityIndex, UtilitySource, audit_build, audit_pair,
    build_arm, context_for, outcomes_from_evidence, score_arms, utility_digest,
    utility_from_outcomes, validate_case_file, validate_corpus,
};
use qoredb_goals::{
    CandidateIdentity, Evidence, ReplayAnswer, ReplayAnswers, ReplayReference, TaskKey,
    verify_replay,
};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/retrieval/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("fixture")
}

fn cases() -> CaseFile {
    let file: CaseFile = serde_json::from_slice(&fixture("cases.json")).expect("cases");
    validate_case_file(&file).expect("valid cases");
    file
}

fn corpus() -> CorpusFile {
    let file: CorpusFile = serde_json::from_slice(&fixture("corpus.json")).expect("corpus");
    validate_corpus(&file).expect("valid corpus");
    file
}

fn answers() -> OracleAnswers {
    let file: OracleAnswers =
        serde_json::from_slice(&fixture("oracle-answers.json")).expect("answers");
    qoredb_goals::retrieval_pilot::validate_answers(&file).expect("valid answers");
    file
}

fn task() -> TaskKey {
    TaskKey::new(
        qoredb_goals::retrieval_pilot::DEFAULT_TASK,
        qoredb_goals::retrieval_pilot::DEFAULT_FAMILY,
    )
}

fn oracle() -> qoredb_goals::OracleIdentity {
    qoredb_goals::OracleIdentity {
        name: qoredb_goals::retrieval_pilot::DEFAULT_ORACLE_NAME.into(),
        version: qoredb_goals::retrieval_pilot::DEFAULT_ORACLE_VERSION.into(),
    }
}

fn baseline(split: Split) -> qoredb_goals::retrieval_pilot::PilotBuild {
    build_arm(
        &cases().cases,
        &corpus(),
        &answers(),
        split,
        Arm::Baseline,
        None,
        "test-baseline",
        &task(),
        &oracle(),
        DEFAULT_K,
        DEFAULT_SLOT_BYTES,
        "test-answers",
        None,
    )
    .expect("baseline build")
}

fn utility_with_fixture_index(split: Split) -> qoredb_goals::retrieval_pilot::PilotBuild {
    let index = fixture_utility();
    build_arm(
        &cases().cases,
        &corpus(),
        &answers(),
        split,
        Arm::Utility,
        Some(&index),
        "test-utility",
        &task(),
        &oracle(),
        DEFAULT_K,
        DEFAULT_SLOT_BYTES,
        "test-answers",
        Some("fixture-utility-digest".into()),
    )
    .expect("utility build")
}

fn fixture_utility() -> UtilityIndex {
    const DISTRACTORS: &[&str] = &[
        "qdb-fallback",
        "qdb-purge",
        "qdb-recorded-axis",
        "qdb-range-rows",
        "qdb-retry-appends",
        "qdb-feed-rows",
        "sched-inclusive-end",
        "sched-adjacent-conflict",
        "sched-tail-fit",
        "sched-scenario-order",
        "qdb-reopen-empty",
    ];
    let mut docs = Vec::new();
    for doc in &corpus().docs {
        let (exposures, accepted) = if DISTRACTORS.contains(&doc.doc_id.as_str()) {
            (3, 0)
        } else if doc.doc_id.starts_with("qdb-") || doc.doc_id.starts_with("sched-") {
            (3, 3)
        } else {
            (0, 0)
        };
        docs.push(DocUtility {
            doc_id: doc.doc_id.clone(),
            exposures,
            accepted,
            utility: (accepted as f64 + 1.0) / (exposures as f64 + 2.0),
        });
    }
    let mut index = UtilityIndex {
        schema: qoredb_goals::retrieval_pilot::UTILITY_SCHEMA.into(),
        formula: "laplace-acceptance-rate".into(),
        utility_weight: 0.35,
        source: UtilitySource {
            outcomes_manifest_digest: "fixture".into(),
            outcomes_evidence_digest: "fixture".into(),
        },
        docs,
        digest: String::new(),
    };
    index.digest = utility_digest(&index).expect("digest");
    index
}

fn verified_evidence(
    build: &qoredb_goals::retrieval_pilot::PilotBuild,
    run_id: &str,
    wrong: &[&str],
) -> Evidence {
    let reference: ReplayReference = serde_json::from_slice(&build.reference).expect("reference");
    let answers = ReplayAnswers {
        schema: "qoredb-goals/replay-answers/v1".into(),
        run_id: run_id.into(),
        answers: reference
            .cases
            .iter()
            .map(|case| ReplayAnswer {
                case_id: case.case_id.clone(),
                answer: Some(if wrong.contains(&case.case_id.as_str()) {
                    "deliberately-wrong-smoke-answer".into()
                } else {
                    case.expected_answer.clone()
                }),
            })
            .collect(),
    };
    let context = context_for(
        &build.reference,
        run_id,
        CandidateIdentity {
            name: "test-candidate".into(),
            version: "1".into(),
        },
        None,
        0,
    )
    .expect("context");
    verify_replay(
        &build.reference,
        &serde_json::to_vec(&answers).unwrap(),
        &serde_json::to_vec(&context).unwrap(),
    )
    .expect("verify")
    .evidence
}

#[test]
fn baseline_packets_are_deterministic_and_budgeted() {
    let first = baseline(Split::Train);
    let second = baseline(Split::Train);
    assert_eq!(
        serde_json::to_vec(&first.tasksheet).unwrap(),
        serde_json::to_vec(&second.tasksheet).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&first.manifest).unwrap(),
        serde_json::to_vec(&second.manifest).unwrap()
    );
    assert_eq!(first.reference, second.reference);
    assert_eq!(first.manifest.cases.len(), 14);
    for record in &first.manifest.cases {
        assert_eq!(record.retrieved_doc_ids.len(), DEFAULT_K);
        let task_case = first
            .tasksheet
            .cases
            .iter()
            .find(|case| case.case_id == record.case_id)
            .expect("task case");
        assert_eq!(task_case.input.len(), record.input_bytes);
        assert!(record.input_bytes > DEFAULT_K * DEFAULT_SLOT_BYTES);
        assert_eq!(record.core_digest.len(), 64);
    }
    let json = serde_json::to_string(&first.tasksheet).unwrap();
    for forbidden in [
        "expected_answer",
        "gold_phrase",
        "\"family\"",
        "\"split\"",
        "\"oracle\"",
    ] {
        assert!(!json.contains(forbidden), "task sheet leaks {forbidden}");
    }
}

#[test]
fn references_are_verifier_eligible_v2() {
    let build = baseline(Split::Train);
    let evidence = verified_evidence(&build, "test-train", &[]);
    assert_eq!(evidence.outcomes.accepted, 14);
    assert_eq!(evidence.outcomes.refused, 0);
    assert_eq!(evidence.task, task());
    assert_eq!(
        evidence.modes,
        vec![qoredb_goals::RunMode::ControlledReplay]
    );
    assert!(
        build
            .reference
            .windows(b"qoredb-goals/replay-reference/v2".len())
            .any(|window| window == b"qoredb-goals/replay-reference/v2")
    );
}

#[test]
fn audit_passes_and_refuses_leaks_and_duplicate_cores() {
    let build = baseline(Split::Train);
    let report = audit_build(&build, &cases().cases, &corpus()).expect("audit");
    assert!(
        report.passed(),
        "{:?}",
        report.failures().collect::<Vec<_>>()
    );

    let mut leaked_corpus = corpus();
    leaked_corpus.docs[0].text.push_str(
        " a default current point read of msg/a must report deleted because the latest marker is a delete",
    );
    let leak_report = audit_build(&build, &cases().cases, &leaked_corpus).expect("audit");
    assert!(!leak_report.passed());
    assert!(
        leak_report
            .failures()
            .any(|check| check.name == "no_gold_phrase_leak")
    );

    let mut duplicated = cases();
    let q01 = duplicated
        .cases
        .iter()
        .find(|case| case.case_id == "q01")
        .expect("q01")
        .clone();
    let mut q07 = duplicated
        .cases
        .iter()
        .find(|case| case.case_id == "q07")
        .expect("q07")
        .clone();
    q07.scenario = q01.scenario;
    q07.query = q01.query;
    if let Some(slot) = duplicated
        .cases
        .iter_mut()
        .find(|case| case.case_id == "q07")
    {
        *slot = q07;
    }
    let duplicate_report = audit_build(&build, &duplicated.cases, &corpus()).expect("audit");
    assert!(!duplicate_report.passed());
    assert!(
        duplicate_report
            .failures()
            .any(|check| check.name == "train_holdout_cores_disjoint")
    );
}

#[test]
fn missing_or_unsupported_cases_are_refused() {
    let mut missing = answers();
    missing.cases.retain(|row| row.case_id != "q01");
    assert!(
        build_arm(
            &cases().cases,
            &corpus(),
            &missing,
            Split::Train,
            Arm::Baseline,
            None,
            "test",
            &task(),
            &oracle(),
            DEFAULT_K,
            DEFAULT_SLOT_BYTES,
            "digest",
            None,
        )
        .is_err()
    );

    let mut unsupported = cases();
    unsupported.cases[0].domain = "other".into();
    assert!(validate_case_file(&unsupported).is_err());
}

#[test]
fn outcomes_and_frozen_utility_follow_the_formula() {
    let build = baseline(Split::Train);
    let evidence = verified_evidence(&build, "test-train", &["q02", "s04"]);
    let outcomes = outcomes_from_evidence(&build.manifest, &evidence, "evidence-file-digest")
        .expect("outcomes");
    assert_eq!(outcomes.cases.len(), 14);
    assert_eq!(outcomes.cases.iter().filter(|row| row.accepted).count(), 12);
    let index = utility_from_outcomes(&outcomes, &corpus().docs, 0.35).expect("utility");
    assert_eq!(index.docs.len(), corpus().docs.len());
    for doc in &index.docs {
        let expected = (doc.accepted as f64 + 1.0) / (doc.exposures as f64 + 2.0);
        assert!((doc.utility - expected).abs() < 1e-12);
    }
    assert_eq!(
        index.source.outcomes_evidence_digest,
        "evidence-file-digest"
    );
}

#[test]
fn utility_arm_is_matched_and_differs_under_fixture_utility() {
    let baseline = baseline(Split::Holdout);
    let utility = utility_with_fixture_index(Split::Holdout);
    let report = audit_pair(&baseline.manifest, &utility.manifest).expect("pair audit");
    assert!(
        report.passed(),
        "{:?}",
        report.failures().collect::<Vec<_>>()
    );
    assert_eq!(
        baseline.manifest.budgets.packet_bytes_by_case.len(),
        utility.manifest.budgets.packet_bytes_by_case.len()
    );
    for (left, right) in baseline
        .manifest
        .budgets
        .packet_bytes_by_case
        .iter()
        .zip(&utility.manifest.budgets.packet_bytes_by_case)
    {
        assert_eq!(left.case_id, right.case_id);
        assert_eq!(left.input_bytes, right.input_bytes);
    }
    assert!(
        baseline
            .manifest
            .cases
            .iter()
            .zip(&utility.manifest.cases)
            .any(|(left, right)| left.retrieved_doc_ids != right.retrieved_doc_ids)
    );
}

#[test]
fn score_pairs_cases_and_refuses_swapped_arms() {
    let baseline = baseline(Split::Holdout);
    let utility = utility_with_fixture_index(Split::Holdout);
    let baseline_evidence = verified_evidence(&baseline, "score-baseline", &["q07", "q10"]);
    let utility_evidence = verified_evidence(&utility, "score-utility", &["s09", "s11"]);
    let report = score_arms(
        &baseline.manifest,
        &baseline_evidence,
        "baseline-evidence-digest",
        &utility.manifest,
        &utility_evidence,
        "utility-evidence-digest",
    )
    .expect("score");
    assert_eq!(report.case_count, 14);
    assert_eq!(report.baseline.accepted, 12);
    assert_eq!(report.utility.accepted, 12);
    assert_eq!(report.paired.baseline_only, 2);
    assert_eq!(report.paired.utility_only, 2);
    assert_eq!(report.paired.both_accepted, 10);
    assert_eq!(report.paired.delta, 0);
    assert!(report.claim.contains("No significance"));
    let domain_counts = |score: &qoredb_goals::retrieval_pilot::ArmScore| {
        score
            .per_domain
            .iter()
            .map(|row| (row.key.clone(), row.attempted, row.accepted))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        domain_counts(&report.baseline),
        vec![("qoredb".into(), 8, 6), ("scheduling".into(), 6, 6)]
    );
    assert_eq!(
        domain_counts(&report.utility),
        vec![("qoredb".into(), 8, 8), ("scheduling".into(), 6, 4)]
    );
    for score in [&report.baseline, &report.utility] {
        assert_eq!(
            score.per_family.iter().map(|row| row.accepted).sum::<u64>(),
            score.accepted
        );
    }

    let mut unaudited = utility_evidence.clone();
    unaudited.labels[0].observation_digest = "forged-label".into();
    assert!(
        score_arms(
            &baseline.manifest,
            &baseline_evidence,
            "baseline-evidence-digest",
            &utility.manifest,
            &unaudited,
            "unverified-evidence-digest",
        )
        .is_err()
    );

    assert!(
        score_arms(
            &utility.manifest,
            &utility_evidence,
            "utility-evidence-digest",
            &baseline.manifest,
            &baseline_evidence,
            "baseline-evidence-digest",
        )
        .is_err()
    );
}

#[test]
fn synthetic_outcomes_are_not_mistaken_for_a_pilot_result() {
    let outcomes = TrainingOutcomes {
        schema: qoredb_goals::retrieval_pilot::OUTCOMES_SCHEMA.into(),
        manifest_digest: "fixture".into(),
        evidence_digest: "fixture".into(),
        cases: vec![OutcomeRow {
            case_id: "q01".into(),
            input_sha256: "fixture".into(),
            accepted: true,
            retrieved_doc_ids: vec!["qdb-latest-delete".into()],
        }],
    };
    let index = utility_from_outcomes(&outcomes, &corpus().docs, 0.35).expect("utility");
    assert_eq!(index.formula, "laplace-acceptance-rate");
    assert!(index.digest.len() == 64);
}
