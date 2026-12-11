//! Typed-answer reasoning study: strict answer parsing, semantic classification
//! and a fail-closed matched-budget scaffold.

use serde::{Deserialize, Serialize};

pub const CASES_SCHEMA: &str = "qoredb-reasoning/cases/v1";
pub const ANSWERS_SCHEMA: &str = "qoredb-reasoning/answers/v1";
pub const TYPED_ANSWERS_SCHEMA: &str = "qoredb-reasoning/typed-answers/v1";
pub const TASKSHEET_SCHEMA: &str = "qoredb-reasoning/tasksheet/v1";
pub const RECEIPT_SCHEMA: &str = "qoredb-reasoning/receipt/v1";
pub const PLAN_SCHEMA: &str = "qoredb-reasoning/matched-plan/v1";
pub const BUDGET_SCHEMA: &str = "qoredb-reasoning/budget-evidence/v1";
pub const TASK: &str = "research.reasoning-structured";
pub const FAMILY: &str = "format-vs-semantics";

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
    pub gold_phrase: String,
    pub scenario: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    pub schema: String,
    pub cases: Vec<CaseSpec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Put,
    Delete,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdNamespace {
    Entity,
    Resource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Booked,
    Free,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TypedAnswer {
    Scalar {
        value: String,
    },
    Integer {
        value: i64,
    },
    Sequence {
        entity: String,
        ops: Vec<Op>,
    },
    IdSet {
        namespace: IdNamespace,
        ids: Vec<String>,
    },
    Status {
        value: Status,
    },
    Spans {
        resource: String,
        spans: Vec<Span>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseAnswer {
    pub case_id: String,
    pub answer: TypedAnswer,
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
pub struct TypedCase {
    pub case_id: String,
    pub domain: String,
    pub probe: String,
    pub answer: TypedAnswer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedAnswerFile {
    pub schema: String,
    pub cases: Vec<TypedCase>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TasksheetCase {
    pub case_id: String,
    pub input: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewTasksheet {
    pub schema: String,
    pub task: String,
    pub run_id: String,
    pub instructions: String,
    pub cases: Vec<TasksheetCase>,
    pub draft: serde_json::Value,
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

impl VerificationReport {
    pub fn is_perfect(&self) -> bool {
        self.accepted as usize == self.cases.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Single,
    Draft,
    Review,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReasoningReceipt {
    pub schema: String,
    pub stage: String,
    pub phase: Phase,
    pub run_id: String,
    pub session: String,
    pub agent: String,
    pub provider: String,
    pub model: String,
    pub variant: Option<String>,
    pub assistant_messages: u64,
    pub tool_steps: u64,
    pub prompt_sha256: String,
    pub prompt_bytes: u64,
    pub answer_sha256: String,
    pub answer_bytes: u64,
    pub finish: String,
    pub tokens: crate::retrieval_repeat::TokenUsage,
    pub cost_usd_reported: f64,
    pub wall_ms: u64,
    pub declared_output_cap: u64,
    #[serde(default)]
    pub config_sha256: String,
    pub refused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    pub raw_sha256: String,
}
