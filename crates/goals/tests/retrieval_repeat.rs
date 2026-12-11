use std::fs;

use qoredb_goals::retrieval_pilot::{
    Arm, CaseFile, CorpusFile, DEFAULT_K, DEFAULT_SLOT_BYTES, DocUtility, OracleAnswers, Split,
    UtilityIndex, UtilitySource, build_arm, utility_digest, validate_case_file, validate_corpus,
};
use qoredb_goals::retrieval_repeat::overlap::audit_overlap;
use qoredb_goals::retrieval_repeat::plan::{PlanInput, build_plan};
use qoredb_goals::{OracleIdentity, TaskKey};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/retrieval/f2/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("fixture")
}

fn prior() -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/retrieval/cases.json",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(path).expect("prior fixture")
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
    TaskKey::new("research.retrieval-f2", "relevance-vs-outcome")
}

fn oracle() -> OracleIdentity {
    OracleIdentity {
        name: "qoredb-retrieval-oracle".into(),
        version: "1".into(),
    }
}

fn fixture_utility() -> UtilityIndex {
    let docs = corpus()
        .docs
        .into_iter()
        .map(|doc| {
            let accepted =
                if doc.doc_id.starts_with("f2q-stale") || doc.doc_id.starts_with("f2s-stale") {
                    0
                } else {
                    3
                };
            DocUtility {
                doc_id: doc.doc_id,
                exposures: 3,
                accepted,
                utility: (accepted as f64 + 1.0) / (3.0 + 2.0),
            }
        })
        .collect::<Vec<_>>();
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

fn build(arm: Arm) -> qoredb_goals::retrieval_pilot::PilotBuild {
    let index = fixture_utility();
    let utility = (arm == Arm::Utility).then_some((&index, "fixture-utility-digest".to_string()));
    build_arm(
        &cases().cases,
        &corpus(),
        &answers(),
        Split::Holdout,
        arm,
        utility.as_ref().map(|(index, _)| *index),
        "f2-holdout",
        &task(),
        &oracle(),
        DEFAULT_K,
        DEFAULT_SLOT_BYTES,
        "fixture-answers-digest",
        utility.map(|(_, digest)| digest),
    )
    .expect("build")
}

#[test]
fn f2_fixtures_pass_the_declared_audits() {
    let report = audit_overlap(
        &cases().cases,
        &serde_json::from_slice::<CaseFile>(&prior())
            .expect("prior cases")
            .cases,
        &corpus(),
    )
    .expect("audit");
    assert!(
        report.passed(),
        "{:?}",
        report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .collect::<Vec<_>>()
    );
}

#[test]
fn plan_binds_byte_identical_repeated_prompts_in_ab_ba_order() {
    let baseline = build(Arm::Baseline);
    let utility = build(Arm::Utility);
    let dir = tempfile::tempdir().expect("tempdir");
    let baseline_path = dir.path().join("baseline-tasksheet.json");
    let utility_path = dir.path().join("utility-tasksheet.json");
    fs::write(
        &baseline_path,
        serde_json::to_vec(&baseline.tasksheet).unwrap(),
    )
    .unwrap();
    fs::write(
        &utility_path,
        serde_json::to_vec(&utility.tasksheet).unwrap(),
    )
    .unwrap();
    let baseline_bytes = fs::read(&baseline_path).unwrap();
    let utility_bytes = fs::read(&utility_path).unwrap();
    assert_eq!(baseline_bytes.len(), utility_bytes.len());
    let order: Vec<String> = ["AB", "BA", "AB", "BA"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let plan = build_plan(&PlanInput {
        baseline_manifest: &baseline.manifest,
        utility_manifest: &utility.manifest,
        baseline_tasksheet_path: &baseline_path,
        utility_tasksheet_path: &utility_path,
        baseline_tasksheet_bytes: &baseline_bytes,
        utility_tasksheet_bytes: &utility_bytes,
        order: &order,
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017",
        responder_variant: "low",
        agent: "retrieval-responder",
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
    })
    .expect("plan");
    assert_eq!(plan.steps.len(), 8);
    let arms: Vec<Arm> = plan.steps.iter().map(|step| step.arm).collect();
    assert_eq!(
        arms,
        vec![
            Arm::Baseline,
            Arm::Utility,
            Arm::Utility,
            Arm::Baseline,
            Arm::Baseline,
            Arm::Utility,
            Arm::Utility,
            Arm::Baseline,
        ]
    );
    assert_eq!(
        plan.baseline_tasksheet_sha256,
        plan.steps[0].tasksheet_sha256
    );
    assert_eq!(
        plan.utility_tasksheet_sha256,
        plan.steps[1].tasksheet_sha256
    );
    assert_eq!(
        plan.steps[2].tasksheet_sha256,
        plan.utility_tasksheet_sha256
    );
    assert_eq!(plan.steps[1].tasksheet_bytes, plan.steps[0].tasksheet_bytes);
}

#[test]
fn plan_refuses_swapped_arms_and_wrong_task_sheet() {
    let baseline = build(Arm::Baseline);
    let utility = build(Arm::Utility);
    let dir = tempfile::tempdir().expect("tempdir");
    let baseline_path = dir.path().join("baseline-tasksheet.json");
    let utility_path = dir.path().join("utility-tasksheet.json");
    fs::write(
        &baseline_path,
        serde_json::to_vec(&baseline.tasksheet).unwrap(),
    )
    .unwrap();
    fs::write(
        &utility_path,
        serde_json::to_vec(&utility.tasksheet).unwrap(),
    )
    .unwrap();
    let baseline_bytes = fs::read(&baseline_path).unwrap();
    let utility_bytes = fs::read(&utility_path).unwrap();
    let order: Vec<String> = ["AB", "BA", "AB", "BA"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let swapped = build_plan(&PlanInput {
        baseline_manifest: &utility.manifest,
        utility_manifest: &baseline.manifest,
        baseline_tasksheet_path: &baseline_path,
        utility_tasksheet_path: &utility_path,
        baseline_tasksheet_bytes: &baseline_bytes,
        utility_tasksheet_bytes: &utility_bytes,
        order: &order,
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017",
        responder_variant: "low",
        agent: "retrieval-responder",
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
    });
    assert!(swapped.is_err());

    let mismatched = build_plan(&PlanInput {
        baseline_manifest: &baseline.manifest,
        utility_manifest: &utility.manifest,
        baseline_tasksheet_path: &baseline_path,
        utility_tasksheet_path: &utility_path,
        baseline_tasksheet_bytes: &utility_bytes,
        utility_tasksheet_bytes: &utility_bytes,
        order: &order,
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017",
        responder_variant: "low",
        agent: "retrieval-responder",
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
    });
    assert!(mismatched.is_err());
}
