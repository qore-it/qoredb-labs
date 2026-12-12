use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::evidence::{
    Accounting, Boundary, Coverage, Dataset, DatasetSemantics, EVIDENCE_SCHEMA, Evidence, Holdout,
    Integrity, Metric, OutcomeAccounting, RunMode, SafetyCheck, SourceKind, runner_label,
};
use crate::model::validate_token;

use super::{
    REPLAY_ANSWERS_SCHEMA, REPLAY_CONTEXT_SCHEMA, REPLAY_MAX_ANSWER_BYTES, REPLAY_MAX_CASES,
    REPLAY_MAX_FILE_BYTES, REPLAY_MAX_ID_BYTES, REPLAY_MAX_INPUT_BYTES, REPLAY_MAX_TEXT_BYTES,
    REPLAY_REFERENCE_SCHEMA, REPLAY_REPORT_SCHEMA, ReplayAnswers, ReplayCase, ReplayContext,
    ReplayReference, ReplayReport, ReplayVerification,
};

/// Verify one exact replay. The returned evidence is bound to the reference,
/// answers, context and candidate digests; no raw answer text is retained.
pub fn verify_replay(
    reference_bytes: &[u8],
    answers_bytes: &[u8],
    context_bytes: &[u8],
) -> Result<ReplayVerification, GoalError> {
    ensure_size("reference", reference_bytes)?;
    ensure_size("answers", answers_bytes)?;
    ensure_size("context", context_bytes)?;

    let reference: ReplayReference = parse(reference_bytes, "reference")?;
    let answers: ReplayAnswers = parse(answers_bytes, "answers")?;
    let context: ReplayContext = parse(context_bytes, "context")?;

    validate_reference(&reference)?;
    validate_context(&context, reference_bytes, &reference)?;
    validate_answers(&answers, &reference, &context)?;

    let oracle_digest = sha256_hex(reference_bytes);
    let answers_digest = sha256_hex(answers_bytes);
    let context_digest = sha256_hex(context_bytes);
    let candidate_digest = digest_of(&context.candidate)?;

    let case_digests: Vec<String> = reference.cases.iter().map(case_digest).collect();
    let cases_digest = digest_of(&case_digests)?;

    let answer_map: BTreeMap<&str, Option<&str>> = answers
        .answers
        .iter()
        .map(|answer| (answer.case_id.as_str(), answer.answer.as_deref()))
        .collect();

    let mut labels = Vec::with_capacity(reference.cases.len());
    let mut accepted = 0_u64;
    let mut missing_answers = 0_u64;
    for (case, case_digest) in reference.cases.iter().zip(&case_digests) {
        let matched = match answer_map.get(case.case_id.as_str()).copied() {
            Some(Some(candidate)) if candidate == case.expected_answer.as_str() => true,
            Some(Some(_)) => false,
            Some(None) | None => {
                missing_answers += 1;
                false
            }
        };
        let label = if matched {
            accepted += 1;
            "accepted"
        } else {
            "rejected"
        };
        labels.push(runner_label(&context.run_id, case_digest, label)?);
    }
    let total = reference.cases.len() as u64;
    let rejected = total - accepted;

    let mut artifacts = BTreeSet::new();
    for digest in [
        &oracle_digest,
        &answers_digest,
        &context_digest,
        &candidate_digest,
        &cases_digest,
    ] {
        artifacts.insert(digest.clone());
    }
    let artifact_digests: Vec<String> = artifacts.into_iter().collect();

    let evidence = Evidence {
        schema: EVIDENCE_SCHEMA.into(),
        run_id: context.run_id.clone(),
        nomination_id: context.nomination_id.clone(),
        task: reference.task.clone(),
        runner: context.runner.clone(),
        environment: context.environment.clone(),
        dataset: Dataset {
            source_kind: SourceKind::SyntheticScreen,
            logical_retained_bytes: 0,
            read_only: true,
            representative_reviewed: false,
            review_note: format!(
                "exact replay of oracle {} {}; synthetic screen; no representative data review",
                reference.oracle.name, reference.oracle.version
            ),
            digest: oracle_digest.clone(),
            semantics: DatasetSemantics {
                source_format: false,
                event_sizes: false,
                transaction_shape: false,
                key_skew: false,
                history_depth: false,
                late_events: false,
                deletions: false,
                retention: false,
                retry_ids: false,
            },
        },
        modes: vec![RunMode::ControlledReplay],
        metrics: BTreeMap::<String, Metric>::new(),
        bounds: BTreeMap::new(),
        outcomes: OutcomeAccounting {
            attempted: total,
            accepted,
            refused: rejected,
            repeated: 0,
            unacknowledged: 0,
            independently_accepted: accepted,
            cost_micro_usd: context.cost_micro_usd,
        },
        labels,
        holdout: Holdout {
            snapshot_digest: cases_digest.clone(),
            case_digests: case_digests.clone(),
        },
        safety: vec![SafetyCheck {
            name: "oracle_integrity".into(),
            passed: true,
        }],
        accounting: Accounting {
            charged: context.charged.clone(),
        },
        integrity: Integrity {
            durability_profile:
                "not applicable: in-memory exact string comparison; no durable store".into(),
            read_verification: format!(
                "operator read reference and answers once; oracle {} {}; raw SHA-256 bound",
                reference.oracle.name, reference.oracle.version
            ),
            backup_verified: false,
            restore_verified: false,
            artifact_digests,
        },
        boundary: Boundary {
            qualified_profile:
                "exact replay observation only; not a storage or product qualification".into(),
            separate_failure_classes: vec!["wrong_answer".into(), "missing_answer".into()],
        },
        coverage: Coverage {
            freshness: "declared, not proven: operator fixed the reference before candidate answers; digest bound"
                .into(),
            coverage: "every reference case; missing or null answers are rejected".into(),
        },
        verification: None,
    };

    let issues = evidence.validate();
    if !issues.is_empty() {
        return Err(GoalError::Invalid(format!(
            "constructed evidence failed validation: {}",
            issues.join("; ")
        )));
    }
    let label_issues = evidence.label_audit_issues();
    if !label_issues.is_empty() {
        return Err(GoalError::Invalid(format!(
            "constructed evidence label audit failed: {}",
            label_issues.join("; ")
        )));
    }

    let report = ReplayReport {
        schema: REPLAY_REPORT_SCHEMA.into(),
        run_id: context.run_id.clone(),
        task: reference.task.clone(),
        candidate_digest,
        case_count: total,
        accepted,
        rejected,
        missing_answers,
        oracle_digest,
        answers_digest,
        context_digest,
        cases_digest: cases_digest.clone(),
        snapshot_digest: cases_digest,
        case_digests,
    };
    Ok(ReplayVerification { evidence, report })
}

fn parse<T: DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T, GoalError> {
    serde_json::from_slice(bytes).map_err(|error| {
        GoalError::Invalid(format!(
            "{label} is not strictly-typed bounded JSON: {error}"
        ))
    })
}

fn ensure_size(label: &str, bytes: &[u8]) -> Result<(), GoalError> {
    if bytes.len() as u64 > REPLAY_MAX_FILE_BYTES {
        return Err(GoalError::Invalid(format!(
            "{label} exceeds {REPLAY_MAX_FILE_BYTES} bytes"
        )));
    }
    Ok(())
}

fn validate_reference(reference: &ReplayReference) -> Result<(), GoalError> {
    if reference.schema != REPLAY_REFERENCE_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "reference schema must be {REPLAY_REFERENCE_SCHEMA}"
        )));
    }
    reference.task.validate()?;
    validate_text("reference oracle name", &reference.oracle.name)?;
    validate_text("reference oracle version", &reference.oracle.version)?;
    if reference.cases.is_empty() {
        return Err(GoalError::Invalid(
            "reference must contain at least one case".into(),
        ));
    }
    if reference.cases.len() > REPLAY_MAX_CASES {
        return Err(GoalError::Invalid(format!(
            "reference has more than {REPLAY_MAX_CASES} cases"
        )));
    }
    let mut ids = BTreeSet::new();
    let mut digests = BTreeSet::new();
    for case in &reference.cases {
        validate_field("case id", &case.case_id, REPLAY_MAX_ID_BYTES)?;
        if !ids.insert(case.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "reference contains duplicate case id {}",
                case.case_id
            )));
        }
        validate_field("case input", &case.input, REPLAY_MAX_INPUT_BYTES)?;
        if case.expected_answer.len() > REPLAY_MAX_ANSWER_BYTES {
            return Err(GoalError::Invalid(format!(
                "case {} expected answer exceeds {REPLAY_MAX_ANSWER_BYTES} bytes",
                case.case_id
            )));
        }
        if !digests.insert(case_digest(case)) {
            return Err(GoalError::Invalid(format!(
                "reference contains duplicate input digest under case {}; exact duplicate inputs cannot become fresh cases",
                case.case_id
            )));
        }
    }
    Ok(())
}

fn validate_answers(
    answers: &ReplayAnswers,
    reference: &ReplayReference,
    context: &ReplayContext,
) -> Result<(), GoalError> {
    if answers.schema != REPLAY_ANSWERS_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "answers schema must be {REPLAY_ANSWERS_SCHEMA}"
        )));
    }
    validate_token("answers run_id", &answers.run_id)?;
    if answers.run_id != context.run_id {
        return Err(GoalError::Invalid(
            "answers run_id does not match the operator context run_id".into(),
        ));
    }
    if answers.answers.len() > REPLAY_MAX_CASES {
        return Err(GoalError::Invalid(format!(
            "answers has more than {REPLAY_MAX_CASES} entries"
        )));
    }
    let known: BTreeSet<&str> = reference
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    let mut seen = BTreeSet::new();
    for answer in &answers.answers {
        validate_field("answer case id", &answer.case_id, REPLAY_MAX_ID_BYTES)?;
        if !known.contains(answer.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "answers contains unknown case id {}",
                answer.case_id
            )));
        }
        if !seen.insert(answer.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "answers contains duplicate case id {}",
                answer.case_id
            )));
        }
        if let Some(text) = &answer.answer
            && text.len() > REPLAY_MAX_ANSWER_BYTES
        {
            return Err(GoalError::Invalid(format!(
                "answer for case {} exceeds {REPLAY_MAX_ANSWER_BYTES} bytes",
                answer.case_id
            )));
        }
    }
    Ok(())
}

fn validate_context(
    context: &ReplayContext,
    reference_bytes: &[u8],
    reference: &ReplayReference,
) -> Result<(), GoalError> {
    if context.schema != REPLAY_CONTEXT_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "context schema must be {REPLAY_CONTEXT_SCHEMA}"
        )));
    }
    validate_token("context run_id", &context.run_id)?;
    if let Some(id) = &context.nomination_id {
        validate_token("context nomination_id", id)?;
    }
    context.task.validate()?;
    if context.task != reference.task {
        return Err(GoalError::Invalid(
            "context task does not match the reference task".into(),
        ));
    }
    if context.oracle != reference.oracle {
        return Err(GoalError::Invalid(
            "context oracle identity does not match the reference oracle".into(),
        ));
    }
    if !context.reviewed {
        return Err(GoalError::Invalid(
            "context must declare the oracle reviewed; review is procedural, not proven".into(),
        ));
    }
    validate_text("runner name", &context.runner.name)?;
    validate_text("runner version", &context.runner.version)?;
    if !context.runner.audited {
        return Err(GoalError::Invalid(
            "context runner must declare an audited channel; self-declaration, not proof".into(),
        ));
    }
    validate_text("environment profile", &context.environment.profile)?;
    validate_text("environment host", &context.environment.host)?;
    validate_text("candidate name", &context.candidate.name)?;
    validate_text("candidate version", &context.candidate.version)?;
    if context.charged.is_empty() {
        return Err(GoalError::Invalid(
            "context must declare at least one charged cost category".into(),
        ));
    }
    let mut categories = BTreeSet::new();
    for category in &context.charged {
        validate_text("charged cost category", category)?;
        if !categories.insert(category.as_str()) {
            return Err(GoalError::Invalid(format!(
                "context contains duplicate charged category {category}"
            )));
        }
    }
    let computed = sha256_hex(reference_bytes);
    if !computed.eq_ignore_ascii_case(&context.reference_digest) {
        return Err(GoalError::Invalid(
            "context reference_digest does not match the supplied reference bytes; stale or forged context"
                .into(),
        ));
    }
    Ok(())
}

fn validate_text(field: &str, value: &str) -> Result<(), GoalError> {
    validate_field(field, value, REPLAY_MAX_TEXT_BYTES)
}

fn validate_field(field: &str, value: &str, max: usize) -> Result<(), GoalError> {
    if value.is_empty() {
        return Err(GoalError::Invalid(format!("{field} must be non-empty")));
    }
    if value.len() > max {
        return Err(GoalError::Invalid(format!("{field} exceeds {max} bytes")));
    }
    if value.contains('\0') {
        return Err(GoalError::Invalid(format!("{field} contains a NUL byte")));
    }
    Ok(())
}

fn case_digest(case: &ReplayCase) -> String {
    sha256_hex(case.input.as_bytes())
}
