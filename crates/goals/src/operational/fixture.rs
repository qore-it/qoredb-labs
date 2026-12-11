use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};

use super::import;
use super::scheduling;
use super::types::{
    CASES_SCHEMA, CaseFile, CaseSpec, ExpectedFile, Split, TASKSHEET_SCHEMA, Tasksheet,
    TasksheetCase,
};

pub const INSTRUCTIONS: &str = "\
You are making frozen operational decisions. Return exactly one JSON object:
{\"schema\":\"qoredb-operational/answers/v1\",\"run_id\":\"<copy from the task sheet>\",\"answers\":[{\"case_id\":\"<id>\",\"answer\":<typed answer>}]}

For each import case, answer with:
{\"kind\":\"decision_matrix\",\"decisions\":[{\"candidate_id\":\"<candidate>\",\"outcome\":\"<one enumerated outcome>\"}]}
Outcomes: resume_ok, missing_cursor, cursor_present, manifest_changed, cursor_store_mismatch, cursor_ahead_of_store, cursor_last_receipt_mismatch, cursor_invalid, lost_ack_conflict.
Use the candidate's cursor, manifest, store and observed head fields. A resume is acceptable only when every identity check matches and any lost-ACK window matches the next chunk records.

For each scheduling case, answer with:
{\"kind\":\"subset\",\"ids\":[\"<job id>\"]}
Select a conflict-free subset under half-open [start,end) intervals that covers every required resource and maximizes total weight. Any subset with maximal weight is correct.

Do not use tools, files, the internet or outside knowledge. Answer every case exactly once; no extra fields. Field order and JSON whitespace do not matter.
";

#[derive(Deserialize)]
struct AnyCaseFile {
    schema: String,
    cases: Vec<PriorCase>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PriorCase {
    pub query: String,
    #[serde(default)]
    pub scenario: Option<Value>,
    #[serde(default)]
    pub candidates: Option<Value>,
    #[serde(default)]
    pub required_resources: Vec<String>,
}

pub fn load_cases(bytes: &[u8]) -> Result<CaseFile, GoalError> {
    let file: CaseFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("cases: {error}")))?;
    if file.schema != CASES_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "cases schema must be {CASES_SCHEMA}"
        )));
    }
    validate(&file.cases)?;
    Ok(file)
}

pub fn load_prior(bytes: &[u8]) -> Result<Vec<PriorCase>, GoalError> {
    let file: AnyCaseFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("prior cases: {error}")))?;
    let _ = file.schema;
    Ok(file.cases)
}

pub fn prior_core_digest(case: &PriorCase) -> Result<String, GoalError> {
    #[derive(serde::Serialize)]
    struct Core<'a> {
        query: &'a str,
        scenario: Option<&'a Value>,
        candidates: Option<&'a Value>,
        required_resources: &'a [String],
    }
    digest_of(&Core {
        query: &case.query,
        scenario: case.scenario.as_ref(),
        candidates: case.candidates.as_ref(),
        required_resources: &case.required_resources,
    })
    .map_err(GoalError::from)
}

pub fn load_expected(bytes: &[u8]) -> Result<ExpectedFile, GoalError> {
    let file: ExpectedFile = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("expected: {error}")))?;
    if file.schema != super::types::EXPECTED_SCHEMA {
        return Err(GoalError::Invalid("expected schema mismatch".into()));
    }
    Ok(file)
}

pub fn validate(cases: &[CaseSpec]) -> Result<(), GoalError> {
    if cases.is_empty() {
        return Err(GoalError::Invalid("cases are empty".into()));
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
        if !matches!(case.domain.as_str(), "import" | "scheduling") {
            return Err(GoalError::Invalid(format!(
                "unsupported domain {}",
                case.domain
            )));
        }
        if case.query.trim().is_empty() || case.candidates.is_empty() {
            return Err(GoalError::Invalid(format!(
                "case {} is empty",
                case.case_id
            )));
        }
        match case.domain.as_str() {
            "import" => {
                import::candidates(&case.candidates)?;
            }
            "scheduling" => {
                scheduling::jobs(&case.candidates)?;
                scheduling::optimal_weight(
                    &scheduling::jobs(&case.candidates)?,
                    &case.required_resources,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn core_digest(case: &CaseSpec) -> Result<String, GoalError> {
    #[derive(serde::Serialize)]
    struct Core<'a> {
        query: &'a str,
        candidates: &'a [Value],
        required_resources: &'a [String],
    }
    digest_of(&Core {
        query: &case.query,
        candidates: &case.candidates,
        required_resources: &case.required_resources,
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
                domain: case.domain.clone(),
                query: case.query.clone(),
                candidates: case.candidates.clone(),
                required_resources: case.required_resources.clone(),
            })
            .collect(),
    })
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

pub fn audit(
    cases: &[CaseSpec],
    expected: &ExpectedFile,
    prior: &[PriorCase],
) -> Result<Vec<Check>, GoalError> {
    let mut checks = Vec::new();
    let train = cases
        .iter()
        .filter(|case| case.split == Split::Train)
        .count();
    let holdout = cases.len() - train;
    let train_i = cases
        .iter()
        .filter(|case| case.split == Split::Train && case.domain == "import")
        .count();
    let train_s = cases
        .iter()
        .filter(|case| case.split == Split::Train && case.domain == "scheduling")
        .count();
    let holdout_i = cases
        .iter()
        .filter(|case| case.split == Split::Holdout && case.domain == "import")
        .count();
    let holdout_s = cases
        .iter()
        .filter(|case| case.split == Split::Holdout && case.domain == "scheduling")
        .count();
    checks.push(Check::new(
        "split_balance",
        train == 4
            && holdout == 4
            && train_i == 2
            && train_s == 2
            && holdout_i == 2
            && holdout_s == 2,
        format!("train {train_i}i+{train_s}s, holdout {holdout_i}i+{holdout_s}s"),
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
    let prior_cores: BTreeSet<String> = prior
        .iter()
        .map(prior_core_digest)
        .collect::<Result<_, _>>()?;
    let reused: Vec<&str> = cases
        .iter()
        .zip(&case_cores)
        .filter(|(_, core)| prior_cores.contains(*core))
        .map(|(case, _)| case.case_id.as_str())
        .collect();
    checks.push(Check::new(
        "prior_core_disjoint",
        reused.is_empty(),
        format!("reused prior cores: {reused:?}"),
    ));

    let expected_import: BTreeMap<&str, usize> = expected
        .cases
        .iter()
        .map(|case| (case.case_id.as_str(), case.decisions.len()))
        .collect();
    let mut issues = Vec::new();
    for case in cases {
        match case.domain.as_str() {
            "import" => {
                let Some(count) = expected_import.get(case.case_id.as_str()) else {
                    issues.push(format!("missing expected decisions for {}", case.case_id));
                    continue;
                };
                if *count != case.candidates.len() {
                    issues.push(format!(
                        "{} expected {} decisions for {} candidates",
                        case.case_id,
                        count,
                        case.candidates.len()
                    ));
                }
            }
            "scheduling" => {
                let jobs = scheduling::jobs(&case.candidates)?;
                scheduling::optimal_weight(&jobs, &case.required_resources)?;
            }
            _ => {}
        }
    }
    checks.push(Check::new(
        "expected_and_solver_coverage",
        issues.is_empty(),
        issues.join("; "),
    ));

    let sheet = tasksheet(cases, "audit", Split::Holdout)?;
    let public = serde_json::to_string(&sheet.cases).map_err(GoalError::from)?;
    let forbidden = ["\"expected\"", "\"optimum\"", "\"gold\"", "\"split\""];
    let leaked: Vec<&str> = forbidden
        .into_iter()
        .filter(|needle| public.contains(needle))
        .collect();
    checks.push(Check::new(
        "public_surface_clean",
        leaked.is_empty(),
        format!("forbidden keys: {leaked:?}"),
    ));
    Ok(checks)
}

pub fn tasksheet_digest(sheet: &Tasksheet) -> Result<String, GoalError> {
    let bytes = serde_json::to_vec(sheet).map_err(GoalError::from)?;
    Ok(sha256_hex(&bytes))
}
