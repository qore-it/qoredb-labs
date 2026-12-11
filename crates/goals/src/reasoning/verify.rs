use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::GoalError;

use super::types::{
    ANSWERS_SCHEMA, AnswerEnvelope, CaseAnswer, CaseSpec, CaseVerdict, IdNamespace, Label, Op,
    Span, TypedAnswer, TypedAnswerFile, VerificationReport,
};

/// Parse the envelope, then classify each answer independently. A bad type or
/// unknown field is `invalid` for that case; a valid wrong value is `semantic`.
pub fn verify(
    answers_bytes: &[u8],
    expected: &TypedAnswerFile,
    cases: &[CaseSpec],
) -> Result<VerificationReport, GoalError> {
    let envelope: AnswerEnvelope = serde_json::from_slice(answers_bytes)
        .map_err(|error| GoalError::Invalid(format!("answers: {error}")))?;
    if envelope.schema != ANSWERS_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "answers schema must be {ANSWERS_SCHEMA}"
        )));
    }
    if envelope.run_id.trim().is_empty() {
        return Err(GoalError::Invalid("answers run_id is empty".into()));
    }
    let expected_map = expected_map(expected)?;
    let case_ids: BTreeSet<&str> = cases.iter().map(|case| case.case_id.as_str()).collect();
    let mut verdicts = Vec::with_capacity(expected.cases.len());
    let mut answers_by_id = BTreeMap::<&str, Vec<&Value>>::new();
    let mut counts = [0u64; 6];

    for value in &envelope.answers {
        let case_id = value
            .get("case_id")
            .and_then(Value::as_str)
            .unwrap_or("<unknown>");
        if !case_ids.contains(case_id) {
            push(
                &mut verdicts,
                &mut counts,
                case_id.into(),
                Label::Unsupported,
                Some("case id is outside the frozen fixture".into()),
            );
        } else {
            answers_by_id.entry(case_id).or_default().push(value);
        }
    }
    for case in cases {
        let case_id = case.case_id.clone();
        let Some(responses) = answers_by_id.get(case_id.as_str()) else {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Missing,
                Some("no answer for this case".into()),
            );
            continue;
        };
        if responses.len() != 1 {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Duplicate,
                Some("case answered more than once".into()),
            );
            continue;
        }
        let Ok(answer) = serde_json::from_value::<CaseAnswer>(responses[0].clone()) else {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Invalid,
                Some("answer does not match the typed case-answer schema".into()),
            );
            continue;
        };
        let Some(want) = expected_map.get(case_id.as_str()) else {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Unsupported,
                Some("no expected typed answer".into()),
            );
            continue;
        };
        match compare(&answer.answer, want) {
            Ok(()) => push(&mut verdicts, &mut counts, case_id, Label::Accepted, None),
            Err(Mismatch::Duplicate(reason)) => push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Duplicate,
                Some(reason),
            ),
            Err(Mismatch::Semantic(reason)) => push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Semantic,
                Some(reason),
            ),
        }
    }
    verdicts.sort_by(|left, right| left.case_id.cmp(&right.case_id));
    Ok(VerificationReport {
        schema: "qoredb-reasoning/verification/v1".into(),
        run_id: envelope.run_id,
        accepted: counts[0],
        semantic: counts[1],
        invalid: counts[2],
        missing: counts[3],
        duplicate: counts[4],
        unsupported: counts[5],
        cases: verdicts,
    })
}

fn expected_map(expected: &TypedAnswerFile) -> Result<BTreeMap<&str, &TypedAnswer>, GoalError> {
    if expected.schema != super::types::TYPED_ANSWERS_SCHEMA {
        return Err(GoalError::Invalid("typed answers schema mismatch".into()));
    }
    let mut map = BTreeMap::new();
    for case in &expected.cases {
        if map.insert(case.case_id.as_str(), &case.answer).is_some() {
            return Err(GoalError::Invalid(format!(
                "duplicate typed answer for {}",
                case.case_id
            )));
        }
    }
    Ok(map)
}

enum Mismatch {
    Semantic(String),
    Duplicate(String),
}

fn compare(actual: &TypedAnswer, expected: &TypedAnswer) -> Result<(), Mismatch> {
    match (actual, expected) {
        (TypedAnswer::Scalar { value: a }, TypedAnswer::Scalar { value: e }) => {
            exact(a, e, "scalar")
        }
        (TypedAnswer::Integer { value: a }, TypedAnswer::Integer { value: e }) => {
            if a == e {
                Ok(())
            } else {
                Err(Mismatch::Semantic(format!("integer {a} != {e}")))
            }
        }
        (
            TypedAnswer::Sequence { entity: a, ops: ao },
            TypedAnswer::Sequence { entity: e, ops: eo },
        ) => {
            if a != e {
                return Err(Mismatch::Semantic("sequence entity scope differs".into()));
            }
            if ao != eo {
                return Err(Mismatch::Semantic(
                    "ordered operation sequence differs".into(),
                ));
            }
            Ok(())
        }
        (
            TypedAnswer::IdSet {
                namespace: an,
                ids: ai,
            },
            TypedAnswer::IdSet {
                namespace: en,
                ids: ei,
            },
        ) => {
            if an != en {
                return Err(Mismatch::Semantic("id namespace differs".into()));
            }
            if ai.len() != ai.iter().collect::<BTreeSet<_>>().len() {
                return Err(Mismatch::Duplicate("id_set repeats an ID".into()));
            }
            let a: BTreeSet<&str> = ai.iter().map(String::as_str).collect();
            let e: BTreeSet<&str> = ei.iter().map(String::as_str).collect();
            if a == e {
                Ok(())
            } else {
                Err(Mismatch::Semantic("id_set members differ".into()))
            }
        }
        (TypedAnswer::Status { value: a }, TypedAnswer::Status { value: e }) => {
            if a == e {
                Ok(())
            } else {
                Err(Mismatch::Semantic("status differs".into()))
            }
        }
        (
            TypedAnswer::Spans {
                resource: a,
                spans: asp,
            },
            TypedAnswer::Spans {
                resource: e,
                spans: esp,
            },
        ) => {
            if a != e {
                return Err(Mismatch::Semantic("span resource scope differs".into()));
            }
            let a = canonical_spans(asp)?;
            let e = canonical_spans(esp)?;
            if a == e {
                Ok(())
            } else {
                Err(Mismatch::Semantic("span set differs".into()))
            }
        }
        _ => Err(Mismatch::Semantic("answer kind differs".into())),
    }
}

fn exact(actual: &str, expected: &str, label: &str) -> Result<(), Mismatch> {
    if actual == expected {
        Ok(())
    } else {
        Err(Mismatch::Semantic(format!(
            "{label} {actual} != {expected}"
        )))
    }
}

fn canonical_spans(spans: &[Span]) -> Result<Vec<Span>, Mismatch> {
    let mut sorted = spans.to_vec();
    sorted.sort_by_key(|span| (span.start, span.end));
    if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(Mismatch::Duplicate("spans repeats an interval".into()));
    }
    Ok(sorted)
}

fn push(
    verdicts: &mut Vec<CaseVerdict>,
    counts: &mut [u64; 6],
    case_id: String,
    label: Label,
    reason: Option<String>,
) {
    let index = match label {
        Label::Accepted => 0,
        Label::Semantic => 1,
        Label::Invalid => 2,
        Label::Missing => 3,
        Label::Duplicate => 4,
        Label::Unsupported => 5,
    };
    counts[index] += 1;
    verdicts.push(CaseVerdict {
        case_id,
        label,
        reason,
    });
}

/// Public helper for tests: a valid typed answer projection.
pub fn sample_op(value: &str) -> Option<Op> {
    match value {
        "put" => Some(Op::Put),
        "delete" => Some(Op::Delete),
        "restore" => Some(Op::Restore),
        _ => None,
    }
}

/// Public helper for tests: namespace for a domain.
pub fn namespace_for(domain: &str) -> IdNamespace {
    match domain {
        "scheduling" => IdNamespace::Resource,
        _ => IdNamespace::Entity,
    }
}
