//! Repeated, counterbalanced retrieval trial: launch plan, usage receipts and
//! a bounded paired scorer.
//!
//! The plan is built from two already-audited arm manifests. The runner only
//! launches the configured responder CLI; the scorer recomputes labels with the
//! exact replay verifier and refuses a contract that does not match the plan.

use serde::{Deserialize, Serialize};

use crate::model::TaskKey;
use crate::retrieval_pilot::Arm;

pub mod overlap;
pub mod plan;
pub mod run;
pub mod score;

#[cfg(test)]
mod tests;

pub const PLAN_SCHEMA: &str = "qoredb-retrieval/repeat-plan/v1";
pub const RECEIPT_SCHEMA: &str = "qoredb-retrieval/usage-receipt/v1";
pub const SCORE_SCHEMA: &str = "qoredb-retrieval/repeat-score/v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    pub position: usize,
    pub repeat: usize,
    pub arm: Arm,
    pub run_id: String,
    pub tasksheet_path: String,
    pub tasksheet_sha256: String,
    pub tasksheet_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatPlan {
    pub schema: String,
    pub task: TaskKey,
    pub repeats: usize,
    pub order: Vec<String>,
    pub responder_model: String,
    pub responder_variant: String,
    pub agent: String,
    pub baseline_tasksheet_sha256: String,
    pub utility_tasksheet_sha256: String,
    pub baseline_manifest_digest: String,
    pub utility_manifest_digest: String,
    pub max_wall_secs: u64,
    pub max_cost_usd: f64,
    pub max_study_usd: f64,
    pub output_token_ceiling: u64,
    pub answer_byte_ceiling: u64,
    pub steps: Vec<PlanStep>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageReceipt {
    pub schema: String,
    pub position: usize,
    pub repeat: usize,
    pub arm: Arm,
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
    pub output_sha256: String,
    pub output_bytes: u64,
    pub finish: String,
    pub tokens: TokenUsage,
    pub cost_usd_reported: f64,
    pub wall_ms: u64,
    pub refused: bool,
    pub refusal: Option<String>,
    pub raw_sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseScore {
    pub case_id: String,
    pub domain: String,
    pub changed: bool,
    pub baseline: Vec<bool>,
    pub utility: Vec<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ArmRepeat {
    pub repeat: usize,
    pub accepted: u64,
    pub accepted_changed: u64,
    pub accepted_identical: u64,
    pub changed_cases: u64,
    pub identical_cases: u64,
    pub cost_usd: f64,
    pub tokens: TokenUsage,
}

#[derive(Clone, Debug, Serialize)]
pub struct RepeatPair {
    pub repeat: usize,
    pub baseline: ArmRepeat,
    pub utility: ArmRepeat,
    pub changed_gain: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DomainRow {
    pub domain: String,
    pub attempted: u64,
    pub baseline_accepted: u64,
    pub utility_accepted: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Disagreement {
    pub cases: u64,
    pub answer_disagreement: u64,
    pub acceptance_disagreement: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CostPerSuccess {
    pub baseline_cost_usd: f64,
    pub utility_cost_usd: f64,
    pub baseline_independent_correct: u64,
    pub utility_independent_correct: u64,
    pub baseline: Option<f64>,
    pub utility: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GateCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct GateReport {
    pub admissible: bool,
    pub supported: bool,
    pub checks: Vec<GateCheck>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RepeatScore {
    pub schema: String,
    pub task: TaskKey,
    pub case_count: u64,
    pub changed_cases: u64,
    pub identical_cases: u64,
    pub repeats: Vec<RepeatPair>,
    pub per_domain: Vec<DomainRow>,
    pub baseline_disagreement: Disagreement,
    pub utility_disagreement: Disagreement,
    pub identical_noise: u64,
    pub pooled_changed_gain: i64,
    pub cost_per_success: CostPerSuccess,
    pub gate: GateReport,
    pub claim: String,
    pub limitations: Vec<String>,
}
