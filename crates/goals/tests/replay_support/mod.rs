use qoredb_goals::replay::{
    CandidateIdentity, OracleIdentity, REPLAY_ANSWERS_SCHEMA, REPLAY_CONTEXT_SCHEMA,
    REPLAY_REFERENCE_SCHEMA, ReplayAnswer, ReplayAnswers, ReplayCase, ReplayContext,
    ReplayReference, ReplayVerification,
};
use qoredb_goals::{ColdState, Environment, GoalError, Runner, TaskKey};

pub fn task() -> TaskKey {
    TaskKey::new("research.replay-example", "exact-answer")
}

pub fn reference_bytes(cases: &[(&str, &str, &str)]) -> Vec<u8> {
    serde_json::to_vec(&ReplayReference {
        schema: REPLAY_REFERENCE_SCHEMA.into(),
        task: task(),
        oracle: OracleIdentity {
            name: "operator-reviewed-answers".into(),
            version: "1".into(),
        },
        cases: cases
            .iter()
            .map(|(case_id, input, expected_answer)| ReplayCase {
                case_id: (*case_id).into(),
                input: (*input).into(),
                expected_answer: (*expected_answer).into(),
            })
            .collect(),
    })
    .unwrap()
}

pub fn answers_bytes(run_id: &str, answers: &[(&str, Option<&str>)]) -> Vec<u8> {
    serde_json::to_vec(&ReplayAnswers {
        schema: REPLAY_ANSWERS_SCHEMA.into(),
        run_id: run_id.into(),
        answers: answers
            .iter()
            .map(|(case_id, answer)| ReplayAnswer {
                case_id: (*case_id).into(),
                answer: answer.map(str::to_string),
            })
            .collect(),
    })
    .unwrap()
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

pub fn expect_error(result: Result<ReplayVerification, GoalError>, needle: &str) {
    match result {
        Ok(_) => panic!("expected an error containing {needle}"),
        Err(error) => {
            let message = error.to_string();
            assert!(message.contains(needle), "{message}");
        }
    }
}
