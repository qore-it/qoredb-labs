//! Operator-run exact holdout verifier for the domain-neutral research loop.
//!
//! Three separated files meet here and nothing else:
//! - a reference supplies case IDs, exact candidate-visible inputs and exact
//!   expected UTF-8 answers;
//! - an answers file supplies only run/case answers, never labels, cost or
//!   eligibility;
//! - a context supplies the operator's task, environment, run, candidate and
//!   reviewed-oracle declaration, and binds itself to the reference bytes.
//!
//! Case identity is SHA-256 of the exact input UTF-8 bytes, not of the case ID
//! or expected answer. Labels are computed by exact equality. Missing, null or
//! wrong answers are rejected; the reference case count is the only denominator.
//! No input text, expected text, answer text or arbitrary command is executed or
//! exported. The resulting [`Evidence`] is a synthetic research observation only:
//! zero logical bytes and no product-capacity claim.

use serde::{Deserialize, Serialize};

use crate::evidence::Environment;
use crate::evidence::{Evidence, Runner};
use crate::model::TaskKey;

mod verify;
pub use verify::verify_replay;

pub const REPLAY_REFERENCE_SCHEMA: &str = "qoredb-goals/replay-reference/v2";
pub const REPLAY_ANSWERS_SCHEMA: &str = "qoredb-goals/replay-answers/v1";
pub const REPLAY_CONTEXT_SCHEMA: &str = "qoredb-goals/replay-context/v1";
pub const REPLAY_REPORT_SCHEMA: &str = "qoredb-goals/replay-report/v1";

/// One input file may not exceed 4 MiB, matching the archive record budget.
pub const REPLAY_MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub const REPLAY_MAX_CASES: usize = 10_000;
pub const REPLAY_MAX_ID_BYTES: usize = 256;
pub const REPLAY_MAX_INPUT_BYTES: usize = 1024 * 1024;
pub const REPLAY_MAX_ANSWER_BYTES: usize = 1024 * 1024;
pub const REPLAY_MAX_TEXT_BYTES: usize = 120;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OracleIdentity {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayCase {
    pub case_id: String,
    /// Exact candidate-visible task text. Case identity is its SHA-256 bytes.
    pub input: String,
    pub expected_answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayReference {
    pub schema: String,
    pub task: TaskKey,
    pub oracle: OracleIdentity,
    pub cases: Vec<ReplayCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayAnswer {
    pub case_id: String,
    /// `None` is an explicit no-selection/failure for this case; a missing entry
    /// has the same outcome. Only an exact UTF-8 string match is accepted.
    #[serde(default)]
    pub answer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayAnswers {
    pub schema: String,
    pub run_id: String,
    pub answers: Vec<ReplayAnswer>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CandidateIdentity {
    pub name: String,
    pub version: String,
}

/// Operator-controlled observation scope. It declares identity, environment,
/// cost and the reviewed oracle, but no labels, answers or outcome values.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayContext {
    pub schema: String,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nomination_id: Option<String>,
    pub task: TaskKey,
    pub runner: Runner,
    pub environment: Environment,
    pub candidate: CandidateIdentity,
    pub oracle: OracleIdentity,
    pub reviewed: bool,
    /// Lowercase SHA-256 of the exact reference file bytes.
    pub reference_digest: String,
    pub cost_micro_usd: u64,
    pub charged: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReplayReport {
    pub schema: String,
    pub run_id: String,
    pub task: TaskKey,
    pub candidate_digest: String,
    pub case_count: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub missing_answers: u64,
    pub oracle_digest: String,
    pub answers_digest: String,
    pub context_digest: String,
    pub cases_digest: String,
    pub snapshot_digest: String,
    pub case_digests: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayVerification {
    pub evidence: Evidence,
    pub report: ReplayReport,
}
