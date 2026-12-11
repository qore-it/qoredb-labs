use serde_json::json;

use crate::canonical::sha256_hex;
use crate::reasoning::fixture::{review_tasksheet, tasksheet};
use crate::reasoning::report::{BudgetEvidence, BudgetProbe, plan};
use crate::reasoning::run::validate_archived_response;
use crate::reasoning::types::{
    CaseSpec, IdNamespace, Label, Op, Phase, ReasoningReceipt, Span, Split, TypedAnswer,
    TypedAnswerFile, TypedCase,
};
use crate::reasoning::verify::verify;
use crate::retrieval_repeat::TokenUsage;

fn case(
    case_id: &str,
    domain: &str,
    family: &str,
    query: &str,
    scenario: serde_json::Value,
) -> CaseSpec {
    CaseSpec {
        case_id: case_id.into(),
        domain: domain.into(),
        family: family.into(),
        split: Split::Train,
        query: query.into(),
        gold_phrase: format!("unique gold phrase for {case_id}"),
        scenario,
    }
}

fn cases() -> Vec<CaseSpec> {
    vec![
        case(
            "q1",
            "qoredb",
            "deletion-latest",
            "What is latest?",
            json!({"kind":"event_log","requests":[],"probe":{"kind":"latest_payload","entity":"art/x"}}),
        ),
        case(
            "q2",
            "qoredb",
            "history-includes-delete",
            "What is history?",
            json!({"kind":"event_log","requests":[],"probe":{"kind":"history_ops","entity":"art/x"}}),
        ),
        case(
            "s1",
            "scheduling",
            "active-at-half-open",
            "What is active?",
            json!({"kind":"schedule","bookings":[],"probe":{"kind":"active_at","at":10}}),
        ),
    ]
}

fn typed() -> TypedAnswerFile {
    TypedAnswerFile {
        schema: crate::reasoning::types::TYPED_ANSWERS_SCHEMA.into(),
        cases: vec![
            TypedCase {
                case_id: "q1".into(),
                domain: "qoredb".into(),
                probe: "latest_payload".into(),
                answer: TypedAnswer::Scalar {
                    value: "deleted".into(),
                },
            },
            TypedCase {
                case_id: "q2".into(),
                domain: "qoredb".into(),
                probe: "history_ops".into(),
                answer: TypedAnswer::Sequence {
                    entity: "art/x".into(),
                    ops: vec![Op::Put, Op::Delete],
                },
            },
            TypedCase {
                case_id: "s1".into(),
                domain: "scheduling".into(),
                probe: "active_at".into(),
                answer: TypedAnswer::IdSet {
                    namespace: IdNamespace::Resource,
                    ids: vec!["H1".into(), "H2".into()],
                },
            },
        ],
    }
}

fn envelope(answers: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema": crate::reasoning::types::ANSWERS_SCHEMA,
        "run_id": "r3-test",
        "answers": answers,
    }))
    .unwrap()
}

#[test]
fn field_order_and_whitespace_are_not_semantic_misses() {
    let answers = json!([
        {"answer":{"value":"deleted","kind":"scalar"},"case_id":"q1"},
        {"case_id":"q2","answer":{"ops":["put","delete"],"entity":"art/x","kind":"sequence"}},
        {"case_id":"s1","answer":{"ids":["H2","H1"],"namespace":"resource","kind":"id_set"}}
    ]);
    let report = verify(&envelope(answers), &typed(), &cases()).expect("verify");
    assert_eq!(report.accepted, 3, "{:?}", report.cases);
    assert!(report.is_perfect());
}

#[test]
fn valid_wrong_values_and_scopes_are_semantic() {
    let answers = json!([
        {"case_id":"q1","answer":{"kind":"scalar","value":"absent"}},
        {"case_id":"q2","answer":{"kind":"sequence","entity":"art/x","ops":["delete","put"]}},
        {"case_id":"s1","answer":{"kind":"id_set","namespace":"entity","ids":["H1","H2"]}}
    ]);
    let report = verify(&envelope(answers), &typed(), &cases()).expect("verify");
    assert_eq!(report.semantic, 3, "{:?}", report.cases);
    assert!(report.cases.iter().all(|verdict| verdict.reason.is_some()));
}

#[test]
fn wrong_types_and_unknown_fields_are_invalid() {
    let answers = json!([
        {"case_id":"q1","answer":{"kind":"integer","value":"deleted"}},
        {"case_id":"q2","answer":{"kind":"scalar","value":"x","extra":1}},
        {"case_id":"s1","answer":{"kind":"id_set","namespace":"resource","ids":["H1","H2"]}}
    ]);
    let report = verify(&envelope(answers), &typed(), &cases()).expect("verify");
    assert_eq!(report.invalid, 2, "{:?}", report.cases);
    assert_eq!(report.missing, 0);
    assert_eq!(report.accepted, 1);
}

#[test]
fn coverage_duplicate_and_unsupported_are_classified() {
    let answers = json!([
        {"case_id":"q1","answer":{"kind":"scalar","value":"deleted"}},
        {"case_id":"q1","answer":{"kind":"scalar","value":"deleted"}},
        {"case_id":"q2","answer":{"kind":"sequence","entity":"art/x","ops":["put","delete"]}},
        {"case_id":"extra","answer":{"kind":"scalar","value":"x"}}
    ]);
    let report = verify(&envelope(answers), &typed(), &cases()).expect("verify");
    assert_eq!(report.duplicate, 1);
    assert_eq!(report.accepted, 1);
    assert_eq!(report.unsupported, 1);
    assert_eq!(report.missing, 1);
}

#[test]
fn duplicate_ids_and_spans_are_duplicate() {
    let mut expected = typed();
    expected.cases.push(TypedCase {
        case_id: "s2".into(),
        domain: "scheduling".into(),
        probe: "merged_spans".into(),
        answer: TypedAnswer::Spans {
            resource: "H1".into(),
            spans: vec![Span { start: 0, end: 10 }],
        },
    });
    let mut all = cases();
    all.push(case(
        "s2",
        "scheduling",
        "span-merge",
        "What are spans?",
        json!({"kind":"schedule","bookings":[],"probe":{"kind":"merged_spans","resource":"H1"}}),
    ));
    let answers = json!([
        {"case_id":"q1","answer":{"kind":"scalar","value":"deleted"}},
        {"case_id":"q2","answer":{"kind":"sequence","entity":"art/x","ops":["put","delete"]}},
        {"case_id":"s1","answer":{"kind":"id_set","namespace":"resource","ids":["H1","H1"]}},
        {"case_id":"s2","answer":{"kind":"spans","resource":"H1","spans":[{"start":0,"end":10},{"start":0,"end":10}]}}
    ]);
    let report = verify(&envelope(answers), &expected, &all).expect("verify");
    assert_eq!(report.duplicate, 2, "{:?}", report.cases);
    assert_eq!(report.accepted, 2);
}

#[test]
fn budget_evidence_and_plan_are_fail_closed() {
    let evidence = BudgetEvidence {
        schema: crate::reasoning::types::BUDGET_SCHEMA.into(),
        field: "limit.output".into(),
        generation_scope: "reasoning+completion".into(),
        prompt_input_separate: true,
        enforced: true,
        probes: vec![
            BudgetProbe {
                cap_tokens: 8,
                input_tokens: 144,
                output_tokens: 0,
                reasoning_tokens: 8,
                finish: "length".into(),
                refused: true,
                config_sha256: "c".repeat(64),
                raw_sha256: "a".repeat(64),
            },
            BudgetProbe {
                cap_tokens: 1024,
                input_tokens: 440,
                output_tokens: 90,
                reasoning_tokens: 21,
                finish: "stop".into(),
                refused: false,
                config_sha256: "d".repeat(64),
                raw_sha256: "b".repeat(64),
            },
        ],
    };
    evidence.check().expect("valid evidence");
    let bytes = serde_json::to_vec(&evidence).unwrap();
    let built = plan(
        &evidence,
        &bytes,
        "openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017",
        "low",
        8192,
        4096,
        4096,
    )
    .expect("plan");
    assert!(built.equal_cap_sum);
    assert!(plan(&evidence, &bytes, "m", "low", 8192, 4096, 2048).is_err());

    let mut bad = evidence.clone();
    bad.enforced = false;
    assert!(bad.check().is_err());
    bad = evidence.clone();
    bad.probes[0].reasoning_tokens = 7;
    assert!(bad.check().is_err());
    bad.probes[0].reasoning_tokens = u64::MAX;
    bad.probes[0].output_tokens = 1;
    assert!(bad.check().is_err());
}

#[test]
fn archived_response_must_bind_raw_text_and_fit_the_generation_cap() {
    let answers = envelope(json!([{"case_id":"q1","answer":{"kind":"scalar","value":"deleted"}}]));
    let text = std::str::from_utf8(&answers).unwrap();
    let raw = format!(
        "{}\n{}\n",
        json!({"type":"text","sessionID":"ses_test","part":{"text":text}}),
        json!({"type":"step_finish","sessionID":"ses_test","part":{"reason":"stop","cost":0.01,"tokens":{"input":200,"output":15,"reasoning":5}}}),
    );
    let mut receipt = ReasoningReceipt {
        schema: crate::reasoning::types::RECEIPT_SCHEMA.into(),
        stage: "test".into(),
        phase: Phase::Single,
        run_id: "r3-test".into(),
        session: "ses_test".into(),
        agent: "responder".into(),
        provider: "test-provider".into(),
        model: "test-model".into(),
        variant: Some("fixed".into()),
        assistant_messages: 1,
        tool_steps: 0,
        prompt_sha256: "a".repeat(64),
        prompt_bytes: 1000,
        answer_sha256: sha256_hex(&answers),
        answer_bytes: answers.len() as u64,
        finish: "stop".into(),
        tokens: TokenUsage {
            input: 200,
            output: 15,
            reasoning: 5,
            ..TokenUsage::default()
        },
        cost_usd_reported: 0.01,
        wall_ms: 20,
        declared_output_cap: 20,
        config_sha256: "b".repeat(64),
        refused: false,
        refusal: None,
        raw_sha256: sha256_hex(raw.as_bytes()),
    };
    validate_archived_response(&receipt, raw.as_bytes(), &answers).expect("matched raw stream");
    receipt.declared_output_cap = 19;
    assert!(validate_archived_response(&receipt, raw.as_bytes(), &answers).is_err());
    receipt.declared_output_cap = 20;
    let altered = envelope(json!([{"case_id":"q1","answer":{"kind":"scalar","value":"absent"}}]));
    receipt.answer_sha256 = sha256_hex(&altered);
    receipt.answer_bytes = altered.len() as u64;
    assert!(validate_archived_response(&receipt, raw.as_bytes(), &altered).is_err());
}

#[test]
fn review_tasksheet_keeps_the_tool_free_rule() {
    let base = tasksheet(&cases(), "r3-test", Split::Train).expect("tasksheet");
    let draft = serde_json::to_vec(&json!({
        "schema": crate::reasoning::types::ANSWERS_SCHEMA,
        "run_id": "r3-test",
        "answers": []
    }))
    .unwrap();
    let review = review_tasksheet(&base, &draft).expect("review tasksheet");
    assert!(review.instructions.contains("Do not call any tool"));
    assert!(review.instructions.contains("Do not use tools"));
    assert_eq!(review.cases.len(), base.cases.len());
    assert_eq!(
        review.draft.get("run_id").and_then(|value| value.as_str()),
        Some("r3-test")
    );
}

#[test]
fn labels_are_serializable() {
    for label in [
        Label::Accepted,
        Label::Semantic,
        Label::Invalid,
        Label::Missing,
        Label::Duplicate,
        Label::Unsupported,
    ] {
        let text = serde_json::to_string(&label).unwrap();
        assert!(!text.is_empty());
    }
}
