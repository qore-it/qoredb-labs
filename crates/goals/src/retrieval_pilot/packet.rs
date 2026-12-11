use std::collections::BTreeMap;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::model::TaskKey;
use crate::replay::OracleIdentity;
use crate::retrieval_pilot::rank::{select_baseline, select_utility};
use crate::retrieval_pilot::types::{
    Arm, Budgets, CaseBudget, CaseRecord, CaseSpec, CorpusFile, MANIFEST_SCHEMA, MemoryDoc,
    OracleAnswers, PILOT_NAME, PacketManifest, PublicSurface, RESPONDER_INSTRUCTIONS,
    ResponderBudget, RetrievalConfig, Split, TASKSHEET_SCHEMA, Tasksheet, TasksheetCase,
    UtilityIndex, WORK_FRAME_SCHEMA, WorkFrame,
};
use crate::retrieval_pilot::{
    answers_by_case, build_reference, core_digest, corpus_digest, validate_answers,
};

pub struct PilotBuild {
    pub tasksheet: Tasksheet,
    pub reference: Vec<u8>,
    pub manifest: PacketManifest,
    pub work_frame: WorkFrame,
}

#[allow(clippy::too_many_arguments)]
pub fn build_arm(
    cases: &[CaseSpec],
    corpus: &CorpusFile,
    answers: &OracleAnswers,
    split: Split,
    arm: Arm,
    utility: Option<&UtilityIndex>,
    run_id: &str,
    task: &TaskKey,
    oracle: &OracleIdentity,
    k: usize,
    slot_bytes: usize,
    answers_file_digest: &str,
    utility_file_digest: Option<String>,
) -> Result<PilotBuild, GoalError> {
    validate_answers(answers)?;
    crate::retrieval_pilot::validate_token("run_id", run_id)?;
    if slot_bytes < 256 {
        return Err(GoalError::Invalid("slot_bytes must be at least 256".into()));
    }
    if k == 0 || k.saturating_mul(slot_bytes) > 1024 * 1024 {
        return Err(GoalError::Invalid(
            "k * slot_bytes must be at least 1 and at most 1 MiB".into(),
        ));
    }
    if let Some(index) = utility {
        crate::retrieval_pilot::validate_utility(index)?;
        if utility_file_digest.is_none() {
            return Err(GoalError::Invalid(
                "utility arm requires the utility file digest".into(),
            ));
        }
    }
    let answer_map = answers_by_case(answers)?;
    let by_id: BTreeMap<&str, &MemoryDoc> = corpus
        .docs
        .iter()
        .map(|doc| (doc.doc_id.as_str(), doc))
        .collect();
    let mut selected = Vec::new();
    for case in cases.iter().filter(|case| case.split == split) {
        let answer = answer_map.get(case.case_id.as_str()).ok_or_else(|| {
            GoalError::Invalid(format!("no oracle answer for case {}", case.case_id))
        })?;
        if answer.domain != case.domain {
            return Err(GoalError::Invalid(format!(
                "oracle answer domain {} does not match case {} domain {}",
                answer.domain, case.case_id, case.domain
            )));
        }
        selected.push((case, answer.answer.clone()));
    }
    if selected.is_empty() {
        return Err(GoalError::Invalid(format!(
            "no cases for split {}",
            split.as_str()
        )));
    }
    let mut inputs = Vec::with_capacity(selected.len());
    let mut expected = Vec::with_capacity(selected.len());
    let mut records = Vec::with_capacity(selected.len());
    for (case, answer) in &selected {
        let docs: Vec<MemoryDoc> = corpus
            .docs
            .iter()
            .filter(|doc| doc.domain == case.domain)
            .cloned()
            .collect();
        if docs.len() < k {
            return Err(GoalError::Invalid(format!(
                "domain {} has {} docs but k is {k}",
                case.domain,
                docs.len()
            )));
        }
        let ranked = match arm {
            Arm::Baseline => select_baseline(&case.query, &docs, k)?,
            Arm::Utility => {
                let index = utility.ok_or_else(|| {
                    GoalError::Invalid("utility arm requires a utility index".into())
                })?;
                select_utility(&case.query, &docs, index, k, index.utility_weight)?
            }
        };
        let input = render_input(case, &ranked, &by_id, slot_bytes)?;
        let input_sha256 = sha256_hex(input.as_bytes());
        records.push(CaseRecord {
            case_id: case.case_id.clone(),
            domain: case.domain.clone(),
            family: case.family.clone(),
            core_digest: core_digest(case)?,
            input_sha256,
            input_bytes: input.len(),
            retrieved_doc_ids: ranked.iter().map(|row| row.doc_id.clone()).collect(),
            ranked,
        });
        inputs.push(input);
        expected.push(answer.clone());
    }
    let reference = build_reference(
        &selected
            .iter()
            .map(|(case, _)| (*case).clone())
            .collect::<Vec<_>>(),
        &inputs,
        &expected,
        task.clone(),
        oracle.clone(),
    )?;
    let instructions_digest = sha256_hex(RESPONDER_INSTRUCTIONS.as_bytes());
    let packet_bytes_by_case = records
        .iter()
        .map(|record| CaseBudget {
            case_id: record.case_id.clone(),
            input_bytes: record.input_bytes,
        })
        .collect();
    let budgets = Budgets {
        packet_bytes_by_case,
        instructions_bytes: RESPONDER_INSTRUCTIONS.len(),
        instructions_digest: instructions_digest.clone(),
        responder: ResponderBudget {
            tool_budget: "one answer file; no other tools or reads".into(),
            model_selection: "session-default; no model override".into(),
            model_override: false,
            recorded_model: None,
            token_measurement: "not-measured".into(),
            cost_measurement: "not-measured".into(),
            wall_clock: "not-enforced-by-generator".into(),
            isolation: "not-claimed".into(),
        },
    };
    let retrieval = RetrievalConfig {
        strategy: match arm {
            Arm::Baseline => "bm25".into(),
            Arm::Utility => "bm25-plus-outcome-utility".into(),
        },
        k,
        slot_bytes,
        utility_weight: utility.map_or(0.0, |index| index.utility_weight),
        utility_digest: utility_file_digest,
        corpus_doc_count: corpus.docs.len(),
    };
    let core_digests: Vec<String> = records.iter().map(|row| row.core_digest.clone()).collect();
    let cases_digest = digest_of(&core_digests).map_err(GoalError::from)?;
    let corpus_hash = corpus_digest(&corpus.docs)?;
    let manifest = PacketManifest {
        schema: MANIFEST_SCHEMA.into(),
        pilot: PILOT_NAME.into(),
        arm,
        split,
        task: task.clone(),
        oracle: oracle.clone(),
        retrieval: retrieval.clone(),
        budgets: budgets.clone(),
        corpus_digest: corpus_hash.clone(),
        answers_digest: answers_file_digest.to_string(),
        cases_digest: cases_digest.clone(),
        cases: records,
    };
    let case_ids = manifest
        .cases
        .iter()
        .map(|row| row.case_id.clone())
        .collect();
    let work_frame = WorkFrame {
        schema: WORK_FRAME_SCHEMA.into(),
        pilot: PILOT_NAME.into(),
        arm,
        split,
        task: task.clone(),
        oracle: oracle.clone(),
        retrieval,
        budgets,
        corpus_digest: corpus_hash,
        cases_digest,
        instructions_digest,
        case_ids,
        core_digests,
        public_surface: PublicSurface {
            tasksheet_schema: TASKSHEET_SCHEMA.into(),
            contains_expected_answers: false,
            contains_case_families: false,
            contains_oracle_digest: false,
            contains_sibling_answers: false,
        },
    };
    let tasksheet = Tasksheet {
        schema: TASKSHEET_SCHEMA.into(),
        pilot: PILOT_NAME.into(),
        run_id: run_id.to_string(),
        instructions: RESPONDER_INSTRUCTIONS.to_string(),
        cases: manifest
            .cases
            .iter()
            .zip(&inputs)
            .map(|(record, input)| TasksheetCase {
                case_id: record.case_id.clone(),
                input: input.clone(),
            })
            .collect(),
    };
    Ok(PilotBuild {
        tasksheet,
        reference,
        manifest,
        work_frame,
    })
}

fn render_input(
    case: &CaseSpec,
    ranked: &[crate::retrieval_pilot::RankedDoc],
    docs: &BTreeMap<&str, &MemoryDoc>,
    slot_bytes: usize,
) -> Result<String, GoalError> {
    let scenario = serde_json::to_string(&case.scenario).map_err(GoalError::from)?;
    let mut out = String::new();
    out.push_str("Scenario:\n");
    out.push_str(&scenario);
    out.push_str("\n\nQuestion:\n");
    out.push_str(&case.query);
    out.push_str("\n\nRetrieved notes (use only these notes):\n");
    for (index, ranked) in ranked.iter().enumerate() {
        let doc = docs.get(ranked.doc_id.as_str()).ok_or_else(|| {
            GoalError::Invalid(format!(
                "selected doc {} is not in the corpus",
                ranked.doc_id
            ))
        })?;
        let header = format!(
            "--- note {} ---\n[{}] {}\n",
            index + 1,
            doc.doc_id,
            doc.title
        );
        if header.len() >= slot_bytes {
            return Err(GoalError::Invalid(format!(
                "slot_bytes {slot_bytes} is too small for doc {} header",
                doc.doc_id
            )));
        }
        let available = slot_bytes - header.len();
        let body = truncate_at_char(&doc.text, available);
        let mut slot = String::with_capacity(slot_bytes);
        slot.push_str(&header);
        slot.push_str(body);
        if slot.len() < slot_bytes {
            slot.push_str(&" ".repeat(slot_bytes - slot.len()));
        }
        out.push_str(&slot);
        out.push('\n');
    }
    out.push_str("\nAnswer format: exactly one token or integer; no explanation.\n");
    Ok(out)
}

fn truncate_at_char(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
