use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::GoalError;

use super::import;
use super::scheduling;
use super::types::{
    ANSWERS_SCHEMA, AnswerEnvelope, CaseAnswer, CaseSpec, CaseVerdict, ExpectedFile, Label,
    OperationalAnswer, VerificationReport,
};

pub fn verify(
    answers_bytes: &[u8],
    cases: &[CaseSpec],
    expected: &ExpectedFile,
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
    let expected_import: BTreeMap<&str, &super::types::ExpectedCase> = expected
        .cases
        .iter()
        .map(|case| (case.case_id.as_str(), case))
        .collect();
    let case_by_id: BTreeMap<&str, &CaseSpec> = cases
        .iter()
        .map(|case| (case.case_id.as_str(), case))
        .collect();
    let mut verdicts = Vec::with_capacity(cases.len());
    let mut counts = [0u64; 6];
    let mut seen = BTreeSet::new();

    for value in &envelope.answers {
        let parsed = serde_json::from_value::<CaseAnswer>(value.clone());
        let case_id = parsed
            .as_ref()
            .map(|answer| answer.case_id.clone())
            .ok()
            .or_else(|| {
                value
                    .get("case_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "<unknown>".into());
        let Some(case) = case_by_id.get(case_id.as_str()) else {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Unsupported,
                Some("case id is outside the frozen fixture".into()),
            );
            continue;
        };
        if !seen.insert(case_id.clone()) {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Duplicate,
                Some("case answered more than once".into()),
            );
            continue;
        }
        let Ok(answer) = parsed else {
            push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Invalid,
                Some("answer does not match the typed operational schema".into()),
            );
            continue;
        };
        match case.domain.as_str() {
            "import" => {
                let OperationalAnswer::DecisionMatrix { decisions } = answer.answer else {
                    push(
                        &mut verdicts,
                        &mut counts,
                        case_id,
                        Label::Invalid,
                        Some("import cases require a decision_matrix answer".into()),
                    );
                    continue;
                };
                let candidates = match import::candidates(&case.candidates) {
                    Ok(candidates) => candidates,
                    Err(error) => {
                        push(
                            &mut verdicts,
                            &mut counts,
                            case_id,
                            Label::Invalid,
                            Some(error.to_string()),
                        );
                        continue;
                    }
                };
                let Some(want) = expected_import.get(case.case_id.as_str()) else {
                    push(
                        &mut verdicts,
                        &mut counts,
                        case_id,
                        Label::Unsupported,
                        Some("no frozen expected import decisions".into()),
                    );
                    continue;
                };
                match import::verify_decisions(&decisions, &candidates, want) {
                    Ok(()) => push(&mut verdicts, &mut counts, case_id, Label::Accepted, None),
                    Err((label, reason)) => {
                        push(&mut verdicts, &mut counts, case_id, label, Some(reason));
                    }
                }
            }
            "scheduling" => {
                let OperationalAnswer::Subset { ids } = answer.answer else {
                    push(
                        &mut verdicts,
                        &mut counts,
                        case_id,
                        Label::Invalid,
                        Some("scheduling cases require a subset answer".into()),
                    );
                    continue;
                };
                let jobs: Vec<scheduling::Job> = match scheduling::jobs(&case.candidates) {
                    Ok(jobs) => jobs,
                    Err(error) => {
                        push(
                            &mut verdicts,
                            &mut counts,
                            case_id,
                            Label::Invalid,
                            Some(error.to_string()),
                        );
                        continue;
                    }
                };
                let optimum = match scheduling::optimal_weight(&jobs, &case.required_resources) {
                    Ok(optimum) => optimum,
                    Err(error) => {
                        push(
                            &mut verdicts,
                            &mut counts,
                            case_id,
                            Label::Invalid,
                            Some(error.to_string()),
                        );
                        continue;
                    }
                };
                match scheduling::verify_subset(&jobs, &case.required_resources, &ids) {
                    Ok(weight) if weight == optimum => {
                        push(&mut verdicts, &mut counts, case_id, Label::Accepted, None)
                    }
                    Ok(weight) => push(
                        &mut verdicts,
                        &mut counts,
                        case_id,
                        Label::Semantic,
                        Some(format!("subset weight {weight} != optimum {optimum}")),
                    ),
                    Err(reason) => push(
                        &mut verdicts,
                        &mut counts,
                        case_id,
                        Label::Semantic,
                        Some(reason),
                    ),
                }
            }
            other => push(
                &mut verdicts,
                &mut counts,
                case_id,
                Label::Unsupported,
                Some(format!("unsupported domain {other}")),
            ),
        }
    }
    for case in cases {
        if !seen.contains(&case.case_id) {
            push(
                &mut verdicts,
                &mut counts,
                case.case_id.clone(),
                Label::Missing,
                Some("no answer for this case".into()),
            );
        }
    }
    verdicts.sort_by(|left, right| left.case_id.cmp(&right.case_id));
    Ok(VerificationReport {
        schema: "qoredb-operational/verification/v1".into(),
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
