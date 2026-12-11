use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use qoredb_goals::model::NOMINATION_SCHEMA;
use qoredb_goals::replay::{
    CandidateIdentity, OracleIdentity, REPLAY_CONTEXT_SCHEMA, ReplayContext, ReplayReport,
};
use qoredb_goals::{
    ColdState, Direction, Environment, Evidence, ModelIdentity, Nomination, PolicyChange,
    PredictedEffect, Runner, TaskKey, VERIFIED_CASE_FRACTION,
};
use serde::{Deserialize, Serialize};

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/replay")
        .join(name)
}

pub fn task() -> TaskKey {
    TaskKey::new("research.replay-example", "exact-answer")
}

pub fn context(
    run_id: &str,
    nomination_id: Option<&str>,
    reference: &[u8],
    cost: u64,
) -> ReplayContext {
    ReplayContext {
        schema: REPLAY_CONTEXT_SCHEMA.into(),
        run_id: run_id.into(),
        nomination_id: nomination_id.map(str::to_string),
        task: task(),
        runner: Runner {
            name: "operator-exact-replay".into(),
            version: "1".into(),
            audited: true,
        },
        environment: Environment {
            profile: "research-exact-replay".into(),
            host: "operator-host".into(),
            cold_state: ColdState::Mixed,
            fs_sync: true,
        },
        candidate: CandidateIdentity {
            name: "research-candidate".into(),
            version: "1".into(),
        },
        oracle: OracleIdentity {
            name: "operator-reviewed-answers".into(),
            version: "1".into(),
        },
        reviewed: true,
        reference_digest: qoredb_goals::canonical::sha256_hex(reference),
        cost_micro_usd: cost,
        charged: vec!["verification".into()],
    }
}

pub fn context_bytes(context: &ReplayContext) -> Vec<u8> {
    serde_json::to_vec(context).unwrap()
}

pub fn nomination(id: &str, holdout: &[String]) -> Nomination {
    Nomination {
        schema: NOMINATION_SCHEMA.into(),
        id: id.into(),
        task: task(),
        model: ModelIdentity {
            name: "research-model".into(),
            version: "1".into(),
            provider: None,
        },
        change: PolicyChange {
            retrieval: Some("exact replay".into()),
            ..PolicyChange::default()
        },
        hypothesis: "exact answers on a fixed reference improve held-out exact-match fraction"
            .into(),
        predicted_effect: PredictedEffect {
            metric: VERIFIED_CASE_FRACTION.into(),
            direction: Direction::Up,
            minimum_relative: 0.01,
        },
        training_case_digests: vec![],
        holdout_case_digests: holdout.to_vec(),
        memory_run_ids: vec![],
    }
}

pub fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> String {
    let path = dir.join(name);
    fs::write(&path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    path.to_str().unwrap().into()
}

pub fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(args)
        .output()
        .unwrap()
}

pub fn passed(result: &Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[derive(Deserialize)]
pub struct VerificationOutput {
    pub report: ReplayReport,
    pub evidence: Evidence,
}

pub fn run_verify(
    reference: &Path,
    answers: &Path,
    context: &str,
    out: &Path,
) -> VerificationOutput {
    let output = cli(&[
        "verify-replay",
        "--reference",
        reference.to_str().unwrap(),
        "--answers",
        answers.to_str().unwrap(),
        "--context",
        context,
        "--out",
        out.to_str().unwrap(),
        "--json",
    ]);
    passed(&output);
    serde_json::from_slice(&output.stdout).unwrap()
}
