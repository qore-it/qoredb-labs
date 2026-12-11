use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};

use super::types::{
    CASES_SCHEMA, CaseFile, CaseSpec, IdNamespace, Split, TASKSHEET_SCHEMA, Tasksheet,
    TasksheetCase, TypedAnswer, TypedAnswerFile,
};

pub const INSTRUCTIONS: &str = "\
You are answering frozen exact questions. Return exactly one JSON object and nothing else:
{\"schema\":\"qoredb-reasoning/answers/v1\",\"run_id\":\"<copy the run_id from this task sheet>\",\"answers\":[{\"case_id\":\"<case_id>\",\"answer\":<typed answer>}]}

Typed answer kinds:
- {\"kind\":\"scalar\",\"value\":\"<token>\"} for payload/delete/absent/empty/no_content/retained_none/unchanged.
- {\"kind\":\"integer\",\"value\":<integer>} for counts, fit minutes, concurrency.
- {\"kind\":\"sequence\",\"entity\":\"<entity>\",\"ops\":[\"put\",\"delete\",\"restore\"]} in commit order.
- {\"kind\":\"id_set\",\"namespace\":\"entity\"|\"resource\",\"ids\":[\"<id>\"]} for ranges, active resources, conflicts.
- {\"kind\":\"status\",\"value\":\"booked\"|\"free\"} for boundary status.
- {\"kind\":\"spans\",\"resource\":\"<resource>\",\"spans\":[{\"start\":<int>,\"end\":<int>}]} for merged half-open spans.

Rules: use only the scenario and question for that case; do not use outside knowledge, tools, files or the internet; answer every case exactly once; do not add fields; use the case's entity or resource exactly; field order and JSON whitespace do not matter.
";

#[derive(Deserialize)]
struct AnyCaseFile {
    schema: String,
    cases: Vec<CaseSpec>,
}

#[derive(Debug)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

impl Check {
    fn new(name: &str, passed: bool, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            passed,
            detail: detail.into(),
        }
    }
}

pub fn load_cases(bytes: &[u8]) -> Result<CaseFile, GoalError> {
    let file: CaseFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("cases: {error}")))?;
    if file.schema != CASES_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "cases schema must be {CASES_SCHEMA}"
        )));
    }
    validate_cases(&file.cases)?;
    Ok(file)
}

pub fn load_prior_cases(bytes: &[u8]) -> Result<Vec<CaseSpec>, GoalError> {
    let file: AnyCaseFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("prior cases: {error}")))?;
    let _ = file.schema;
    Ok(file.cases)
}

pub fn load_typed(bytes: &[u8]) -> Result<TypedAnswerFile, GoalError> {
    let file: TypedAnswerFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("typed answers: {error}")))?;
    if file.schema != super::types::TYPED_ANSWERS_SCHEMA {
        return Err(GoalError::Invalid("typed answers schema mismatch".into()));
    }
    Ok(file)
}

pub fn validate_cases(cases: &[CaseSpec]) -> Result<(), GoalError> {
    if cases.is_empty() || cases.len() > 1000 {
        return Err(GoalError::Invalid("case count must be in 1..=1000".into()));
    }
    let mut ids = BTreeSet::new();
    for case in cases {
        crate::model::validate_token("case_id", &case.case_id)?;
        if !ids.insert(case.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "duplicate case_id {}",
                case.case_id
            )));
        }
        if !matches!(case.domain.as_str(), "qoredb" | "scheduling") {
            return Err(GoalError::Invalid(format!(
                "unsupported domain {}",
                case.domain
            )));
        }
        if case.query.trim().is_empty() || case.gold_phrase.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "case {} has an empty query or gold phrase",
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

pub fn core_digest(case: &CaseSpec) -> Result<String, GoalError> {
    #[derive(serde::Serialize)]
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

pub fn tasksheet(cases: &[CaseSpec], run_id: &str, split: Split) -> Result<Tasksheet, GoalError> {
    crate::model::validate_token("run_id", run_id)?;
    let mut selected: Vec<&CaseSpec> = cases.iter().filter(|case| case.split == split).collect();
    selected.sort_by(|left, right| left.case_id.cmp(&right.case_id));
    if selected.is_empty() {
        return Err(GoalError::Invalid("no cases for split".into()));
    }
    Ok(Tasksheet {
        schema: TASKSHEET_SCHEMA.into(),
        task: super::types::TASK.into(),
        run_id: run_id.into(),
        instructions: INSTRUCTIONS.into(),
        cases: selected
            .into_iter()
            .map(|case| TasksheetCase {
                case_id: case.case_id.clone(),
                input: render_input(case),
            })
            .collect(),
    })
}

pub fn review_tasksheet(
    base: &Tasksheet,
    draft_bytes: &[u8],
) -> Result<super::types::ReviewTasksheet, GoalError> {
    let draft: Value = serde_json::from_slice(draft_bytes)
        .map_err(|error| GoalError::Invalid(format!("draft answers: {error}")))?;
    let mut instructions = String::new();
    instructions.push_str(&base.instructions);
    instructions.push_str(
        "\n\nA draft typed answer set is included under draft. Check every answer against its case and return the corrected complete answer set in the same qoredb-reasoning/answers/v1 schema. Do not use tools, files or the internet. Do not call any tool. Field order and JSON whitespace do not matter; use the case entity or resource exactly.",
    );
    Ok(super::types::ReviewTasksheet {
        schema: base.schema.clone(),
        task: base.task.clone(),
        run_id: base.run_id.clone(),
        instructions,
        cases: base.cases.clone(),
        draft,
    })
}

pub fn render_input(case: &CaseSpec) -> String {
    format!(
        "Scenario:\n{}\n\nQuestion:\n{}",
        serde_json::to_string(&case.scenario).expect("scenario serializes"),
        case.query
    )
}

pub fn audit(
    cases: &[CaseSpec],
    typed: &TypedAnswerFile,
    prior: &[CaseSpec],
) -> Result<Vec<Check>, GoalError> {
    let mut checks = Vec::new();
    let train = cases
        .iter()
        .filter(|case| case.split == Split::Train)
        .count();
    let holdout = cases.len() - train;
    let train_q = cases
        .iter()
        .filter(|case| case.split == Split::Train && case.domain == "qoredb")
        .count();
    let train_s = train - train_q;
    let holdout_q = cases
        .iter()
        .filter(|case| case.split == Split::Holdout && case.domain == "qoredb")
        .count();
    let holdout_s = holdout - holdout_q;
    checks.push(Check::new(
        "split_balance",
        train == 12
            && holdout == 12
            && train_q == 6
            && train_s == 6
            && holdout_q == 6
            && holdout_s == 6,
        format!("train {train_q}q+{train_s}s, holdout {holdout_q}q+{holdout_s}s"),
    ));

    let mut cores = BTreeSet::new();
    let mut duplicates = Vec::new();
    let mut case_cores = Vec::new();
    for case in cases {
        let core = core_digest(case)?;
        if !cores.insert(core.clone()) {
            duplicates.push(case.case_id.clone());
        }
        case_cores.push(core);
    }
    checks.push(Check::new(
        "case_cores_unique",
        duplicates.is_empty(),
        format!("duplicate cores: {duplicates:?}"),
    ));
    let prior_cores: BTreeSet<String> = prior.iter().map(core_digest).collect::<Result<_, _>>()?;
    let reused: Vec<&str> = cases
        .iter()
        .zip(&case_cores)
        .filter(|(_, core)| prior_cores.contains(*core))
        .map(|(case, _)| case.case_id.as_str())
        .collect();
    checks.push(Check::new(
        "prior_core_disjoint",
        reused.is_empty(),
        format!("reused F1/F2 cores: {reused:?}"),
    ));

    let mut leaks = Vec::new();
    for case in cases {
        if render_input(case).contains(&case.gold_phrase) {
            leaks.push(case.case_id.clone());
        }
    }
    checks.push(Check::new(
        "public_surface_clean",
        leaks.is_empty(),
        format!("gold phrase leaked in: {leaks:?}"),
    ));

    let expected: BTreeMap<&str, &TypedAnswer> = typed
        .cases
        .iter()
        .map(|case| (case.case_id.as_str(), &case.answer))
        .collect();
    let ids: BTreeSet<&str> = cases.iter().map(|case| case.case_id.as_str()).collect();
    let mut typed_issues = Vec::new();
    for case in &typed.cases {
        if !ids.contains(case.case_id.as_str()) {
            typed_issues.push(format!("extra typed case {}", case.case_id));
        }
    }
    for case in cases {
        let Some(answer) = expected.get(case.case_id.as_str()) else {
            typed_issues.push(format!("missing typed answer {}", case.case_id));
            continue;
        };
        let expected_namespace = if case.domain == "scheduling" {
            IdNamespace::Resource
        } else {
            IdNamespace::Entity
        };
        match answer {
            TypedAnswer::IdSet { namespace, .. } if *namespace != expected_namespace => {
                typed_issues.push(format!("wrong namespace {}", case.case_id));
            }
            TypedAnswer::Sequence { entity, .. } => {
                let probe = case
                    .scenario
                    .get("probe")
                    .and_then(|probe| probe.get("entity"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if entity != probe {
                    typed_issues.push(format!("wrong sequence scope {}", case.case_id));
                }
            }
            TypedAnswer::Spans { resource, .. } => {
                let probe = case
                    .scenario
                    .get("probe")
                    .and_then(|probe| probe.get("resource"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if resource != probe {
                    typed_issues.push(format!("wrong span scope {}", case.case_id));
                }
            }
            _ => {}
        }
    }
    checks.push(Check::new(
        "typed_answers_consistent",
        typed_issues.is_empty(),
        typed_issues.join("; "),
    ));

    let sheet = tasksheet(cases, "audit", Split::Holdout)?;
    let public = serde_json::to_string(&sheet).map_err(GoalError::from)?;
    let forbidden = ["gold_phrase", "expected_answer", "\"family\"", "\"split\""];
    let leaked: Vec<&str> = forbidden
        .into_iter()
        .filter(|needle| public.contains(needle))
        .collect();
    checks.push(Check::new(
        "tasksheet_keys",
        leaked.is_empty(),
        format!("forbidden keys: {leaked:?}"),
    ));
    Ok(checks)
}

pub fn tasksheet_digest(sheet: &Tasksheet) -> Result<String, GoalError> {
    let bytes = serde_json::to_vec(sheet).map_err(GoalError::from)?;
    Ok(sha256_hex(&bytes))
}
