use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::evidence::{ColdState, Environment, Runner};
use crate::model::TaskKey;
use crate::replay::{
    CandidateIdentity, OracleIdentity, ReplayCase, ReplayContext, ReplayReference,
};

use super::types::{
    ANSWERS_SCHEMA, CASES_SCHEMA, CORPUS_SCHEMA, CaseFile, CaseSpec, CorpusFile, DocUtility,
    MemoryDoc, OracleAnswer, OracleAnswers, UTILITY_SCHEMA, UtilityIndex, UtilitySource,
};

#[derive(Serialize)]
struct UtilityPayload {
    schema: String,
    formula: String,
    utility_weight: f64,
    source: UtilitySource,
    docs: Vec<DocUtility>,
}

pub fn core_digest(case: &CaseSpec) -> Result<String, GoalError> {
    #[derive(Serialize)]
    struct Core<'a> {
        query: &'a str,
        scenario: &'a Value,
    }
    digest_of(&Core {
        query: &case.query,
        scenario: &case.scenario,
    })
    .map_err(GoalError::from)
}

pub fn corpus_digest(docs: &[MemoryDoc]) -> Result<String, GoalError> {
    let mut sorted = docs.to_vec();
    sorted.sort_by(|a, b| a.doc_id.cmp(&b.doc_id));
    digest_of(&sorted).map_err(GoalError::from)
}

pub fn answers_digest(rows: &[OracleAnswer]) -> Result<String, GoalError> {
    let json = serde_json::to_string(rows).map_err(GoalError::from)?;
    Ok(sha256_hex(json.as_bytes()))
}

pub fn utility_digest(index: &UtilityIndex) -> Result<String, GoalError> {
    digest_of(&UtilityPayload {
        schema: index.schema.clone(),
        formula: index.formula.clone(),
        utility_weight: index.utility_weight,
        source: index.source.clone(),
        docs: index.docs.clone(),
    })
    .map_err(GoalError::from)
}

pub fn validate_case_file(file: &CaseFile) -> Result<(), GoalError> {
    if file.schema != CASES_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "cases schema must be {CASES_SCHEMA}"
        )));
    }
    if file.cases.is_empty() {
        return Err(GoalError::Invalid("cases file has no cases".into()));
    }
    if file.cases.len() > 10_000 {
        return Err(GoalError::Invalid(
            "cases file exceeds the 10,000-case replay limit".into(),
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for case in &file.cases {
        validate_token("case_id", &case.case_id)?;
        if !ids.insert(case.case_id.clone()) {
            return Err(GoalError::Invalid(format!(
                "duplicate case_id {}",
                case.case_id
            )));
        }
        if !matches!(case.domain.as_str(), "qoredb" | "scheduling") {
            return Err(GoalError::Invalid(format!(
                "case {} has unsupported domain {}",
                case.case_id, case.domain
            )));
        }
        validate_token("family", &case.family)?;
        if case.query.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "case {} has an empty query",
                case.case_id
            )));
        }
        if case.gold_phrase.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "case {} has an empty gold_phrase",
                case.case_id
            )));
        }
        if !case.scenario.is_object() {
            return Err(GoalError::Invalid(format!(
                "case {} scenario must be an object",
                case.case_id
            )));
        }
    }
    Ok(())
}

pub fn validate_corpus(file: &CorpusFile) -> Result<(), GoalError> {
    if file.schema != CORPUS_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "corpus schema must be {CORPUS_SCHEMA}"
        )));
    }
    if file.docs.is_empty() {
        return Err(GoalError::Invalid("corpus has no docs".into()));
    }
    let mut ids = std::collections::BTreeSet::new();
    for doc in &file.docs {
        validate_token("doc_id", &doc.doc_id)?;
        if !ids.insert(doc.doc_id.clone()) {
            return Err(GoalError::Invalid(format!(
                "duplicate doc_id {}",
                doc.doc_id
            )));
        }
        if !matches!(doc.domain.as_str(), "qoredb" | "scheduling") {
            return Err(GoalError::Invalid(format!(
                "doc {} has unsupported domain {}",
                doc.doc_id, doc.domain
            )));
        }
        if doc.title.trim().is_empty() || doc.text.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "doc {} has an empty title or text",
                doc.doc_id
            )));
        }
    }
    Ok(())
}

pub fn validate_answers(file: &OracleAnswers) -> Result<(), GoalError> {
    if file.schema != ANSWERS_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "answers schema must be {ANSWERS_SCHEMA}"
        )));
    }
    let mut ids = std::collections::BTreeSet::new();
    for row in &file.cases {
        validate_token("answer case_id", &row.case_id)?;
        if !ids.insert(row.case_id.clone()) {
            return Err(GoalError::Invalid(format!(
                "duplicate answer case_id {}",
                row.case_id
            )));
        }
        if row.answer.is_empty() {
            return Err(GoalError::Invalid(format!(
                "answer for {} is empty",
                row.case_id
            )));
        }
    }
    let expected = answers_digest(&file.cases)?;
    if expected != file.digest {
        return Err(GoalError::Invalid(
            "answers digest does not match the answers list".into(),
        ));
    }
    Ok(())
}

pub fn validate_utility(index: &UtilityIndex) -> Result<(), GoalError> {
    if index.schema != UTILITY_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "utility schema must be {UTILITY_SCHEMA}"
        )));
    }
    if index.formula != "laplace-acceptance-rate" {
        return Err(GoalError::Invalid(
            "utility formula must be laplace-acceptance-rate".into(),
        ));
    }
    if !index.utility_weight.is_finite() || index.utility_weight <= 0.0 {
        return Err(GoalError::Invalid(
            "utility weight must be finite and positive".into(),
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for doc in &index.docs {
        validate_token("utility doc_id", &doc.doc_id)?;
        if !ids.insert(doc.doc_id.clone()) {
            return Err(GoalError::Invalid(format!(
                "duplicate utility doc_id {}",
                doc.doc_id
            )));
        }
        if doc.accepted > doc.exposures {
            return Err(GoalError::Invalid(format!(
                "utility for {} has more accepted cases than exposures",
                doc.doc_id
            )));
        }
        if !doc.utility.is_finite() || !(0.0..=1.0).contains(&doc.utility) {
            return Err(GoalError::Invalid(format!(
                "utility for {} must be in [0,1]",
                doc.doc_id
            )));
        }
        let expected = (doc.accepted as f64 + 1.0) / (doc.exposures as f64 + 2.0);
        if (expected - doc.utility).abs() > 1e-12 {
            return Err(GoalError::Invalid(format!(
                "utility for {} does not match its counts",
                doc.doc_id
            )));
        }
    }
    let expected = utility_digest(index)?;
    if expected != index.digest {
        return Err(GoalError::Invalid(
            "utility digest does not match its payload".into(),
        ));
    }
    Ok(())
}

pub fn answers_by_case(file: &OracleAnswers) -> Result<BTreeMap<&str, &OracleAnswer>, GoalError> {
    validate_answers(file)?;
    Ok(file
        .cases
        .iter()
        .map(|row| (row.case_id.as_str(), row))
        .collect())
}

pub fn build_reference(
    cases: &[CaseSpec],
    inputs: &[String],
    expected: &[String],
    task: TaskKey,
    oracle: OracleIdentity,
) -> Result<Vec<u8>, GoalError> {
    if cases.len() != inputs.len() || cases.len() != expected.len() {
        return Err(GoalError::Invalid(
            "reference input or answer count does not match case count".into(),
        ));
    }
    let replay_cases: Vec<ReplayCase> = cases
        .iter()
        .zip(inputs)
        .zip(expected)
        .map(|((case, input), expected_answer)| ReplayCase {
            case_id: case.case_id.clone(),
            input: input.clone(),
            expected_answer: expected_answer.clone(),
        })
        .collect();
    let reference = ReplayReference {
        schema: crate::replay::REPLAY_REFERENCE_SCHEMA.into(),
        task,
        oracle,
        cases: replay_cases,
    };
    serde_json::to_vec_pretty(&reference).map_err(GoalError::from)
}

pub fn build_context(
    reference_bytes: &[u8],
    run_id: &str,
    candidate: CandidateIdentity,
    nomination_id: Option<String>,
    cost_micro_usd: u64,
) -> Result<ReplayContext, GoalError> {
    validate_token("run_id", run_id)?;
    let reference: ReplayReference = serde_json::from_slice(reference_bytes)
        .map_err(|error| GoalError::Invalid(format!("reference: {error}")))?;
    if reference.schema != crate::replay::REPLAY_REFERENCE_SCHEMA {
        return Err(GoalError::Invalid(
            "reference schema must be replay-reference/v2".into(),
        ));
    }
    Ok(ReplayContext {
        schema: crate::replay::REPLAY_CONTEXT_SCHEMA.into(),
        run_id: run_id.to_string(),
        nomination_id,
        task: reference.task,
        runner: Runner {
            name: "operator-exact-replay".into(),
            version: "1".into(),
            audited: true,
        },
        environment: Environment {
            profile: "retrieval-pilot-local".into(),
            host: "operator-host".into(),
            cold_state: ColdState::Mixed,
            fs_sync: true,
        },
        candidate,
        oracle: reference.oracle,
        reviewed: true,
        reference_digest: sha256_hex(reference_bytes),
        cost_micro_usd,
        charged: vec!["verification".into()],
    })
}

pub fn validate_token(label: &str, value: &str) -> Result<(), GoalError> {
    crate::model::validate_token(label, value)
}
