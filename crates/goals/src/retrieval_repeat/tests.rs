use std::fs;

use crate::canonical::sha256_hex;
use crate::model::TaskKey;
use crate::replay::{ReplayAnswer, ReplayAnswers};
use crate::retrieval_pilot::Arm;
use crate::retrieval_repeat::plan::validate_order;
use crate::retrieval_repeat::run::{StreamSummary, parse_run_stream};
use crate::retrieval_repeat::score::{
    GateInput, check_answer_set, check_step_coverage, check_unique_sessions, evaluate_gate,
    validate_receipt,
};
use crate::retrieval_repeat::{
    ArmRepeat, CostPerSuccess, DomainRow, PlanStep, RepeatPair, RepeatPlan, TokenUsage,
    UsageReceipt,
};

fn sample_stream() -> String {
    [
        r#"{"type":"step_start","sessionID":"ses_test","part":{"type":"step-start"}}"#,
        r#"{"type":"text","sessionID":"ses_test","part":{"type":"text","text":"{\"schema\":\"qoredb-goals/replay-answers/v1\",\"run_id\":\"f2-holdout\",\"answers\":[{\"case_id\":\"f2h01\",\"answer\":\"deleted\"}]}"}}"#,
        r#"{"type":"step_finish","sessionID":"ses_test","part":{"type":"step-finish","reason":"stop","cost":0.001,"tokens":{"input":100,"output":12,"reasoning":2,"cache":{"read":50,"write":0}}}}"#,
    ]
    .join("\n")
}

fn step() -> PlanStep {
    PlanStep {
        position: 1,
        repeat: 1,
        arm: Arm::Baseline,
        run_id: "f2-holdout".into(),
        tasksheet_path: "unused".into(),
        tasksheet_sha256: sha256_hex(b"frozen prompt"),
        tasksheet_bytes: 13,
    }
}

fn plan() -> RepeatPlan {
    RepeatPlan {
        schema: "qoredb-retrieval/repeat-plan/v1".into(),
        task: TaskKey::new("research.retrieval-f2", "relevance-vs-outcome"),
        repeats: 4,
        order: vec!["AB".into(), "BA".into(), "AB".into(), "BA".into()],
        responder_model: "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017".into(),
        responder_variant: "low".into(),
        agent: "retrieval-responder".into(),
        baseline_tasksheet_sha256: sha256_hex(b"frozen prompt"),
        utility_tasksheet_sha256: sha256_hex(b"frozen prompt"),
        baseline_manifest_digest: "fixture".into(),
        utility_manifest_digest: "fixture".into(),
        max_wall_secs: 240,
        max_cost_usd: 0.05,
        max_study_usd: 1.0,
        output_token_ceiling: 4096,
        answer_byte_ceiling: 16384,
        steps: Vec::new(),
    }
}

fn receipt_for(stream: &StreamSummary) -> UsageReceipt {
    UsageReceipt {
        schema: "qoredb-retrieval/usage-receipt/v1".into(),
        position: 1,
        repeat: 1,
        arm: Arm::Baseline,
        run_id: "f2-holdout".into(),
        session: stream.session.clone().unwrap_or_default(),
        agent: "retrieval-responder".into(),
        provider: "openrouter-white-bullet".into(),
        model: "deepseek/deepseek-v4.1-flash-1017".into(),
        variant: Some("low".into()),
        assistant_messages: 1,
        tool_steps: 0,
        prompt_sha256: sha256_hex(b"frozen prompt"),
        prompt_bytes: 13,
        output_sha256: sha256_hex(stream.text.as_bytes()),
        output_bytes: stream.text.len() as u64,
        finish: stream.finish.clone().unwrap_or_default(),
        tokens: stream.tokens.expect("tokens"),
        cost_usd_reported: stream.cost.expect("cost"),
        wall_ms: 1000,
        refused: false,
        refusal: None,
        raw_sha256: sha256_hex(sample_stream().as_bytes()),
    }
}

#[test]
fn order_is_exactly_ab_ba_ab_ba() {
    let good: Vec<String> = ["AB", "BA", "AB", "BA"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(validate_order(&good).is_ok());
    for bad in [
        vec![
            "AB".to_string(),
            "AB".to_string(),
            "AB".to_string(),
            "AB".to_string(),
        ],
        vec!["AB".to_string(), "BA".to_string(), "AB".to_string()],
        vec![
            "AB".to_string(),
            "BA".to_string(),
            "AB".to_string(),
            "AB".to_string(),
        ],
    ] {
        assert!(validate_order(&bad).is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn stream_extracts_exact_text_and_provider_usage() {
    let summary = parse_run_stream(&sample_stream());
    assert_eq!(summary.session.as_deref(), Some("ses_test"));
    assert_eq!(summary.finish.as_deref(), Some("stop"));
    assert_eq!(summary.cost, Some(0.001));
    assert_eq!(
        summary.tokens,
        Some(TokenUsage {
            input: 100,
            output: 12,
            reasoning: 2,
            cache_read: 50,
            cache_write: 0,
        })
    );
    assert!(summary.text.contains("\"answer\":\"deleted\""));
    assert_eq!(summary.tool_events, 0);
}

#[test]
fn stream_counts_tool_and_error_events() {
    let stdout = [
        r#"{"type":"tool","sessionID":"ses_x","part":{"type":"tool-call"}}"#,
        r#"{"type":"error","sessionID":"ses_x","error":"boom"}"#,
    ]
    .join("\n");
    let summary = parse_run_stream(&stdout);
    assert_eq!(summary.tool_events, 1);
    assert_eq!(summary.errors, vec!["boom".to_string()]);
}

fn valid_plan() -> RepeatPlan {
    let mut plan = plan();
    let mut steps = Vec::new();
    for repeat in 1..=4 {
        let pair = plan.order[repeat - 1].clone();
        for (offset, token) in pair.chars().enumerate() {
            let arm = match token {
                'A' => Arm::Baseline,
                'B' => Arm::Utility,
                _ => unreachable!(),
            };
            steps.push(PlanStep {
                position: (repeat - 1) * 2 + offset + 1,
                repeat,
                arm,
                ..step()
            });
        }
    }
    plan.steps = steps;
    plan
}

#[test]
fn plan_vector_refuses_duplicate_missing_reorder_and_shift() {
    let plan = valid_plan();
    assert!(check_step_coverage(&plan).is_ok());

    let mut duplicate = plan.clone();
    duplicate.steps[1].arm = Arm::Baseline;
    assert!(check_step_coverage(&duplicate).is_err());

    let mut missing = plan.clone();
    missing.steps.pop();
    assert!(check_step_coverage(&missing).is_err());

    let mut reordered = plan.clone();
    reordered.steps.swap(0, 1);
    assert!(check_step_coverage(&reordered).is_err());

    let mut shifted = plan.clone();
    shifted.steps[2].position = 7;
    assert!(check_step_coverage(&shifted).is_err());

    let mut wrong_repeat = plan.clone();
    wrong_repeat.steps[3].repeat = 1;
    assert!(check_step_coverage(&wrong_repeat).is_err());

    let mut unequal_bytes = plan.clone();
    unequal_bytes.steps[4].tasksheet_bytes += 1;
    assert!(check_step_coverage(&unequal_bytes).is_err());

    let mut bad_hash = plan.clone();
    bad_hash.steps[1].tasksheet_sha256 = "f".repeat(64);
    assert!(check_step_coverage(&bad_hash).is_err());

    let mut bad_run = plan.clone();
    bad_run.steps[0].run_id.clear();
    assert!(check_step_coverage(&bad_run).is_err());
}

#[test]
fn receipt_contract_refuses_mismatch_and_fake_usage() {
    let dir = tempfile::tempdir().expect("tempdir");
    let stream = parse_run_stream(&sample_stream());
    fs::write(dir.path().join("raw.jsonl"), sample_stream().as_bytes()).unwrap();
    fs::write(dir.path().join("answers.json"), stream.text.as_bytes()).unwrap();
    let receipt = receipt_for(&stream);
    let plan = plan();
    let step = step();
    assert!(validate_receipt(&plan, &step, &receipt, dir.path()).is_ok());

    let mut wrong_prompt = receipt.clone();
    wrong_prompt.prompt_sha256 = "0".repeat(64);
    assert!(validate_receipt(&plan, &step, &wrong_prompt, dir.path()).is_err());

    let mut wrong_model = receipt.clone();
    wrong_model.model = "other/model".into();
    assert!(validate_receipt(&plan, &step, &wrong_model, dir.path()).is_err());

    let mut no_tokens = receipt.clone();
    no_tokens.tokens = TokenUsage::default();
    assert!(validate_receipt(&plan, &step, &no_tokens, dir.path()).is_err());

    let mut zero_cost = receipt.clone();
    zero_cost.cost_usd_reported = 0.0;
    assert!(validate_receipt(&plan, &step, &zero_cost, dir.path()).is_err());

    let mut over_ceiling = receipt.clone();
    over_ceiling.cost_usd_reported = 0.5;
    assert!(validate_receipt(&plan, &step, &over_ceiling, dir.path()).is_err());

    let mut tooled = receipt.clone();
    tooled.tool_steps = 1;
    assert!(validate_receipt(&plan, &step, &tooled, dir.path()).is_err());

    let fabricated = UsageReceipt {
        cost_usd_reported: 0.002,
        tokens: TokenUsage {
            input: 99,
            ..receipt.tokens
        },
        ..receipt.clone()
    };
    assert!(validate_receipt(&plan, &step, &fabricated, dir.path()).is_err());

    let mut empty_session = receipt.clone();
    empty_session.session.clear();
    assert!(validate_receipt(&plan, &step, &empty_session, dir.path()).is_err());
}

#[test]
fn receipt_refuses_answers_not_parsed_from_its_raw_stream() {
    let dir = tempfile::tempdir().expect("tempdir");
    let stream = parse_run_stream(&sample_stream());
    fs::write(dir.path().join("raw.jsonl"), sample_stream().as_bytes()).unwrap();
    fs::write(dir.path().join("answers.json"), b"{}").unwrap();
    let receipt = receipt_for(&stream);
    assert!(validate_receipt(&plan(), &step(), &receipt, dir.path()).is_err());
}

#[test]
fn receipt_refuses_mixed_sessions_and_multiple_completions() {
    let stream = parse_run_stream(&sample_stream());
    let mut mixed = sample_stream();
    mixed.push('\n');
    mixed.push_str(r#"{"type":"step_start","sessionID":"ses_other","part":{"type":"step-start"}}"#);
    let parsed = parse_run_stream(&mixed);
    assert_eq!(parsed.sessions.len(), 2);
    assert_eq!(parsed.completions, 1);
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("raw.jsonl"), mixed.as_bytes()).unwrap();
    fs::write(dir.path().join("answers.json"), parsed.text.as_bytes()).unwrap();
    let mut receipt = receipt_for(&stream);
    receipt.raw_sha256 = sha256_hex(mixed.as_bytes());
    assert!(validate_receipt(&plan(), &step(), &receipt, dir.path()).is_err());

    let mut twice = sample_stream();
    twice.push('\n');
    twice.push_str(
        r#"{"type":"step_finish","sessionID":"ses_test","part":{"type":"step-finish","reason":"stop","cost":0.001,"tokens":{"input":100,"output":12,"reasoning":2,"cache":{"read":50,"write":0}}}}"#,
    );
    let parsed = parse_run_stream(&twice);
    assert_eq!(parsed.completions, 2);
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("raw.jsonl"), twice.as_bytes()).unwrap();
    fs::write(dir.path().join("answers.json"), parsed.text.as_bytes()).unwrap();
    let mut receipt = receipt_for(&stream);
    receipt.raw_sha256 = sha256_hex(twice.as_bytes());
    assert!(validate_receipt(&plan(), &step(), &receipt, dir.path()).is_err());
}

#[test]
fn answer_set_and_session_contracts_are_strict() {
    let answers = ReplayAnswers {
        schema: "qoredb-goals/replay-answers/v1".into(),
        run_id: "r".into(),
        answers: vec![ReplayAnswer {
            case_id: "a".into(),
            answer: Some("1".into()),
        }],
    };
    let expected = vec!["a".to_string()];
    assert!(check_answer_set(&answers, &expected).is_ok());

    let missing = ReplayAnswers {
        answers: Vec::new(),
        ..answers.clone()
    };
    assert!(check_answer_set(&missing, &expected).is_err());

    let null = ReplayAnswers {
        answers: vec![ReplayAnswer {
            case_id: "a".into(),
            answer: None,
        }],
        ..answers.clone()
    };
    assert!(check_answer_set(&null, &expected).is_err());

    let duplicate = ReplayAnswers {
        answers: vec![
            ReplayAnswer {
                case_id: "a".into(),
                answer: Some("1".into()),
            },
            ReplayAnswer {
                case_id: "a".into(),
                answer: Some("2".into()),
            },
        ],
        ..answers.clone()
    };
    assert!(check_answer_set(&duplicate, &expected).is_err());

    assert!(check_unique_sessions(&["ses_a", "ses_b"]).is_ok());
    assert!(check_unique_sessions(&["ses_a", "ses_a"]).is_err());
    assert!(check_unique_sessions(&[""]).is_err());
}

fn arm_repeat(repeat: usize, cro: u64, cid: u64, cost: f64) -> ArmRepeat {
    ArmRepeat {
        repeat,
        accepted: cro + cid,
        accepted_changed: cro,
        accepted_identical: cid,
        changed_cases: 12,
        identical_cases: 12,
        cost_usd: cost,
        tokens: TokenUsage::default(),
    }
}

fn pair(repeat: usize, baseline_cro: u64, utility_cro: u64) -> RepeatPair {
    RepeatPair {
        repeat,
        changed_gain: utility_cro as i64 - baseline_cro as i64,
        baseline: arm_repeat(repeat, baseline_cro, 8, 0.004),
        utility: arm_repeat(repeat, utility_cro, 8, 0.004),
    }
}

fn cost(
    independent_baseline: u64,
    independent_utility: u64,
    baseline: f64,
    utility: f64,
) -> CostPerSuccess {
    CostPerSuccess {
        baseline_cost_usd: baseline,
        utility_cost_usd: utility,
        baseline_independent_correct: independent_baseline,
        utility_independent_correct: independent_utility,
        baseline: Some(baseline),
        utility: Some(utility),
    }
}

fn domains(regression: bool) -> Vec<DomainRow> {
    vec![
        DomainRow {
            domain: "qoredb".into(),
            attempted: 48,
            baseline_accepted: if regression { 44 } else { 36 },
            utility_accepted: 40,
        },
        DomainRow {
            domain: "scheduling".into(),
            attempted: 48,
            baseline_accepted: 40,
            utility_accepted: 40,
        },
    ]
}

#[test]
fn gate_requires_positive_gain_every_repeat() {
    let repeats = vec![pair(1, 4, 6), pair(2, 4, 4), pair(3, 4, 6), pair(4, 4, 6)];
    let report = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(false),
        pooled_changed_gain: 6,
        identical_noise: 1,
        cost_per_success: &cost(30, 32, 0.016, 0.016),
        contract_ok: true,
    });
    assert!(!report.supported);
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.name == "changed_gain_positive_all_repeats" && !check.passed)
    );
}

#[test]
fn gate_refuses_gain_not_exceeding_identical_noise() {
    let repeats = vec![pair(1, 4, 5), pair(2, 4, 5), pair(3, 4, 5), pair(4, 4, 5)];
    let report = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(false),
        pooled_changed_gain: 4,
        identical_noise: 4,
        cost_per_success: &cost(30, 32, 0.016, 0.016),
        contract_ok: true,
    });
    assert!(!report.supported);
}

#[test]
fn gate_refuses_domain_regression_and_higher_cost() {
    let repeats = vec![pair(1, 4, 6), pair(2, 4, 6), pair(3, 4, 6), pair(4, 4, 6)];
    let regression = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(true),
        pooled_changed_gain: 8,
        identical_noise: 1,
        cost_per_success: &cost(30, 32, 0.016, 0.016),
        contract_ok: true,
    });
    assert!(!regression.supported);

    let expensive = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(false),
        pooled_changed_gain: 8,
        identical_noise: 1,
        cost_per_success: &cost(30, 28, 0.016, 0.020),
        contract_ok: true,
    });
    assert!(!expensive.supported);
}

#[test]
fn gate_supports_a_valid_matched_result() {
    let repeats = vec![pair(1, 4, 6), pair(2, 4, 6), pair(3, 4, 6), pair(4, 4, 6)];
    let report = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(false),
        pooled_changed_gain: 8,
        identical_noise: 2,
        cost_per_success: &cost(28, 30, 0.020, 0.016),
        contract_ok: true,
    });
    assert!(report.admissible);
    assert!(report.supported, "{:?}", report.checks);
}

#[test]
fn contract_flag_gates_admissibility() {
    let repeats = vec![pair(1, 4, 6); 4];
    let report = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &domains(false),
        pooled_changed_gain: 8,
        identical_noise: 1,
        cost_per_success: &cost(28, 30, 0.020, 0.016),
        contract_ok: false,
    });
    assert!(!report.admissible);
    assert!(!report.supported);
}
