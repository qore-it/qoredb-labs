//! Operational calibration: executable import/cursor decisions and constrained
//! scheduling subsets, with typed fixed actions and an independent finite solver.

use serde::{Deserialize, Serialize};

pub const CASES_SCHEMA: &str = "qoredb-operational/cases/v1";
pub const EXPECTED_SCHEMA: &str = "qoredb-operational/expected/v1";
pub const ANSWERS_SCHEMA: &str = "qoredb-operational/answers/v1";
pub const TASKSHEET_SCHEMA: &str = "qoredb-operational/tasksheet/v1";
pub const TASK: &str = "research.operational-failures";
pub const FAMILY: &str = "workflow-decisions";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    Train,
    Holdout,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseSpec {
    pub case_id: String,
    pub domain: String,
    pub family: String,
    pub split: Split,
    pub query: String,
    pub candidates: Vec<serde_json::Value>,
    #[serde(default)]
    pub required_resources: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    pub schema: String,
    pub cases: Vec<CaseSpec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportOutcome {
    ResumeOk,
    MissingCursor,
    CursorPresent,
    ManifestChanged,
    CursorStoreMismatch,
    CursorAheadOfStore,
    CursorLastReceiptMismatch,
    CursorInvalid,
    LostAckConflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub candidate_id: String,
    pub outcome: ImportOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OperationalAnswer {
    DecisionMatrix { decisions: Vec<Decision> },
    Subset { ids: Vec<String> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseAnswer {
    pub case_id: String,
    pub answer: OperationalAnswer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerEnvelope {
    pub schema: String,
    pub run_id: String,
    pub answers: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedCase {
    pub case_id: String,
    pub decisions: Vec<Decision>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedFile {
    pub schema: String,
    pub cases: Vec<ExpectedCase>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TasksheetCase {
    pub case_id: String,
    pub domain: String,
    pub query: String,
    pub candidates: Vec<serde_json::Value>,
    #[serde(default)]
    pub required_resources: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tasksheet {
    pub schema: String,
    pub task: String,
    pub run_id: String,
    pub instructions: String,
    pub cases: Vec<TasksheetCase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    Accepted,
    Semantic,
    Invalid,
    Missing,
    Duplicate,
    Unsupported,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseVerdict {
    pub case_id: String,
    pub label: Label,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerificationReport {
    pub schema: String,
    pub run_id: String,
    pub accepted: u64,
    pub semantic: u64,
    pub invalid: u64,
    pub missing: u64,
    pub duplicate: u64,
    pub unsupported: u64,
    pub cases: Vec<CaseVerdict>,
}
