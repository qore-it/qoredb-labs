use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};

use super::solver;
use super::types::{
    CASES_SCHEMA, CaseFile, CaseSpec, Split, TASKSHEET_SCHEMA, Tasksheet, TasksheetCase,
};

pub const INSTRUCTIONS: &str = "\
You are selecting a frozen coupled scheduling plan. Return exactly one JSON object:
{\"schema\":\"qoredb-coupled/answers/v1\",\"run_id\":\"<copy from the task sheet>\",\"answers\":[{\"case_id\":\"<id>\",\"answer\":{\"kind\":\"subset\",\"ids\":[\"<job id>\"]}}]}

Rules for every case:
- Each job occupies every resource in its resources list for its half-open [start,end) window. Two selected jobs conflict if they share a resource and their windows overlap.
- The shared crew capacity applies at every minute across all selected jobs. A selected job's crew is counted once for its whole window.
- A selected job must also select every job in its requires list.
- At most one job from each exclusive_group may be selected.
- Every resource in required_resources must be covered by at least one selected job.
- Maximize total weight. Any subset with the maximum feasible weight is correct.

Do not use tools, files, the internet or outside knowledge. Answer every case exactly once; no extra fields. Field order and JSON whitespace do not matter.
";

#[derive(Clone, Debug, Deserialize)]
pub struct PriorCase {
    pub query: String,
    #[serde(default)]
    pub scenario: Option<Value>,
    #[serde(default)]
    pub candidates: Option<Value>,
    #[serde(default)]
    pub jobs: Option<Value>,
    #[serde(default)]
    pub required_resources: Vec<String>,
}

#[derive(Deserialize)]
struct AnyCaseFile {
    schema: String,
    cases: Vec<PriorCase>,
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
        if case.domain != "scheduling" {
            return Err(GoalError::Invalid(format!(
                "unsupported domain {}",
                case.domain
            )));
        }
        if case.query.trim().is_empty() || case.jobs.is_empty() {
            return Err(GoalError::Invalid(format!(
                "case {} is empty",
                case.case_id
            )));
        }
        if case.crew_capacity <= 0 {
            return Err(GoalError::Invalid(format!(
                "case {} has non-positive crew capacity",
                case.case_id
            )));
        }
        let jobs = solver::jobs(&case.jobs)?;
        solver::optimal_weight(&jobs, case.crew_capacity, &case.required_resources)?;
    }
    Ok(())
}

pub fn core_digest(case: &CaseSpec) -> Result<String, GoalError> {
    #[derive(serde::Serialize)]
    struct Core<'a> {
        query: &'a str,
        jobs: &'a [Value],
        crew_capacity: i64,
        required_resources: &'a [String],
    }
    digest_of(&Core {
        query: &case.query,
        jobs: &case.jobs,
        crew_capacity: case.crew_capacity,
        required_resources: &case.required_resources,
    })
    .map_err(GoalError::from)
}

pub fn prior_core_digest(case: &PriorCase) -> Result<String, GoalError> {
    #[derive(serde::Serialize)]
    struct Core<'a> {
        query: &'a str,
        scenario: Option<&'a Value>,
        candidates: Option<&'a Value>,
        jobs: Option<&'a Value>,
        required_resources: &'a [String],
    }
    digest_of(&Core {
        query: &case.query,
        scenario: case.scenario.as_ref(),
        candidates: case.candidates.as_ref(),
        jobs: case.jobs.as_ref(),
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
                query: case.query.clone(),
                jobs: case.jobs.clone(),
                crew_capacity: case.crew_capacity,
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

pub fn audit(cases: &[CaseSpec], prior: &[PriorCase]) -> Result<Vec<Check>, GoalError> {
    let mut checks = Vec::new();
    let train = cases
        .iter()
        .filter(|case| case.split == Split::Train)
        .count();
    let holdout = cases.len() - train;
    checks.push(Check::new(
        "split_balance",
        train == 4 && holdout == 4,
        format!("train {train}, holdout {holdout}"),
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
    let mut issues = Vec::new();
    for case in cases {
        let jobs = solver::jobs(&case.jobs)?;
        let optimum = solver::optimal_weight(&jobs, case.crew_capacity, &case.required_resources)?;
        if optimum == 0 {
            issues.push(format!("case {} has zero optimum", case.case_id));
        }
    }
    checks.push(Check::new(
        "solver_coverage",
        issues.is_empty(),
        issues.join("; "),
    ));
    let sheet = tasksheet(cases, "audit", Split::Holdout)?;
    let public = serde_json::to_string(&sheet.cases).map_err(GoalError::from)?;
    let forbidden = ["\"expected\"", "\"optimum\"", "\"split\""];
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
