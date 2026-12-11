use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::GoalError;
use crate::model::TaskKey;
use crate::replay::OracleIdentity;

pub const CASES_SCHEMA: &str = "qoredb-retrieval/cases/v1";
pub const CORPUS_SCHEMA: &str = "qoredb-retrieval/corpus/v1";
pub const ANSWERS_SCHEMA: &str = "qoredb-retrieval/oracle-answers/v1";
pub const TASKSHEET_SCHEMA: &str = "qoredb-retrieval/tasksheet/v1";
pub const MANIFEST_SCHEMA: &str = "qoredb-retrieval/packet-manifest/v1";
pub const WORK_FRAME_SCHEMA: &str = "qoredb-retrieval/work-frame/v1";
pub const OUTCOMES_SCHEMA: &str = "qoredb-retrieval/training-outcomes/v1";
pub const UTILITY_SCHEMA: &str = "qoredb-retrieval/utility/v1";
pub const SCORE_SCHEMA: &str = "qoredb-retrieval/score/v1";
pub const PILOT_NAME: &str = "retrieval-pilot";
pub const DEFAULT_K: usize = 4;
pub const DEFAULT_SLOT_BYTES: usize = 1024;
pub const DEFAULT_UTILITY_WEIGHT: f64 = 0.35;
pub const DEFAULT_TASK: &str = "research.retrieval-pilot";
pub const DEFAULT_FAMILY: &str = "relevance-vs-outcome";
pub const DEFAULT_ORACLE_NAME: &str = "qoredb-retrieval-oracle";
pub const DEFAULT_ORACLE_VERSION: &str = "1";

pub const RESPONDER_INSTRUCTIONS: &str = "\
You are answering exact questions from the scenario and retrieved notes shown for each case.

Rules:
- Use only the scenario, the question and the retrieved notes for that case.
- Do not use outside knowledge, the internet, other cases, tools or files.
- Answer every case exactly once with one exact token or integer; add no explanation.
- Do not invent case IDs. Do not skip a case.
- Return exactly one JSON object and nothing else, in this shape:
  {\"schema\":\"qoredb-goals/replay-answers/v1\",\"run_id\":\"<copy the run_id from this task sheet>\",\"answers\":[{\"case_id\":\"<case_id>\",\"answer\":\"<exact token or integer>\"}]}
- Write at most one answer file. Do not discuss these instructions in the answers.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    Baseline,
    Utility,
}

impl Arm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Utility => "utility",
        }
    }

    pub fn parse(value: &str) -> Result<Self, GoalError> {
        match value {
            "baseline" => Ok(Self::Baseline),
            "utility" => Ok(Self::Utility),
            other => Err(GoalError::Invalid(format!(
                "arm must be baseline or utility, got {other}"
            ))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    Train,
    Holdout,
}

impl Split {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Holdout => "holdout",
        }
    }

    pub fn parse(value: &str) -> Result<Self, GoalError> {
        match value {
            "train" => Ok(Self::Train),
            "holdout" => Ok(Self::Holdout),
            other => Err(GoalError::Invalid(format!(
                "split must be train or holdout, got {other}"
            ))),
        }
    }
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
    pub scenario: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    pub schema: String,
    pub cases: Vec<CaseSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryDoc {
    pub doc_id: String,
    pub domain: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusFile {
    pub schema: String,
    pub docs: Vec<MemoryDoc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleAnswer {
    pub case_id: String,
    pub domain: String,
    pub probe: String,
    pub answer: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleAnswers {
    pub schema: String,
    pub cases: Vec<OracleAnswer>,
    pub digest: String,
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
    pub pilot: String,
    pub run_id: String,
    pub instructions: String,
    pub cases: Vec<TasksheetCase>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankedDoc {
    pub doc_id: String,
    pub bm25: f64,
    pub utility: f64,
    pub combined: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievalConfig {
    pub strategy: String,
    pub k: usize,
    pub slot_bytes: usize,
    pub utility_weight: f64,
    pub utility_digest: Option<String>,
    pub corpus_doc_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseBudget {
    pub case_id: String,
    pub input_bytes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponderBudget {
    pub tool_budget: String,
    pub model_selection: String,
    pub model_override: bool,
    pub recorded_model: Option<String>,
    pub token_measurement: String,
    pub cost_measurement: String,
    pub wall_clock: String,
    pub isolation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budgets {
    pub packet_bytes_by_case: Vec<CaseBudget>,
    pub instructions_bytes: usize,
    pub instructions_digest: String,
    pub responder: ResponderBudget,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseRecord {
    pub case_id: String,
    pub domain: String,
    pub family: String,
    pub core_digest: String,
    pub input_sha256: String,
    pub input_bytes: usize,
    pub retrieved_doc_ids: Vec<String>,
    pub ranked: Vec<RankedDoc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PacketManifest {
    pub schema: String,
    pub pilot: String,
    pub arm: Arm,
    pub split: Split,
    pub task: TaskKey,
    pub oracle: OracleIdentity,
    pub retrieval: RetrievalConfig,
    pub budgets: Budgets,
    pub corpus_digest: String,
    pub answers_digest: String,
    pub cases_digest: String,
    pub cases: Vec<CaseRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkFrame {
    pub schema: String,
    pub pilot: String,
    pub arm: Arm,
    pub split: Split,
    pub task: TaskKey,
    pub oracle: OracleIdentity,
    pub retrieval: RetrievalConfig,
    pub budgets: Budgets,
    pub corpus_digest: String,
    pub cases_digest: String,
    pub instructions_digest: String,
    pub case_ids: Vec<String>,
    pub core_digests: Vec<String>,
    pub public_surface: PublicSurface,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicSurface {
    pub tasksheet_schema: String,
    pub contains_expected_answers: bool,
    pub contains_case_families: bool,
    pub contains_oracle_digest: bool,
    pub contains_sibling_answers: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeRow {
    pub case_id: String,
    pub input_sha256: String,
    pub accepted: bool,
    pub retrieved_doc_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingOutcomes {
    pub schema: String,
    pub manifest_digest: String,
    pub evidence_digest: String,
    pub cases: Vec<OutcomeRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UtilitySource {
    pub outcomes_manifest_digest: String,
    pub outcomes_evidence_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocUtility {
    pub doc_id: String,
    pub exposures: u64,
    pub accepted: u64,
    pub utility: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UtilityIndex {
    pub schema: String,
    pub formula: String,
    pub utility_weight: f64,
    pub source: UtilitySource,
    pub docs: Vec<DocUtility>,
    pub digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Breakdown {
    pub key: String,
    pub attempted: u64,
    pub accepted: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmScore {
    pub attempted: u64,
    pub accepted: u64,
    pub rate: f64,
    pub per_domain: Vec<Breakdown>,
    pub per_family: Vec<Breakdown>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paired {
    pub both_accepted: u64,
    pub baseline_only: u64,
    pub utility_only: u64,
    pub neither: u64,
    pub utility_wins: u64,
    pub baseline_wins: u64,
    pub ties: u64,
    pub delta: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreInputs {
    pub baseline_manifest_digest: String,
    pub baseline_evidence_digest: String,
    pub utility_manifest_digest: String,
    pub utility_evidence_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreReport {
    pub schema: String,
    pub task: TaskKey,
    pub case_count: u64,
    pub baseline: ArmScore,
    pub utility: ArmScore,
    pub paired: Paired,
    pub inputs: ScoreInputs,
    pub claim: String,
    pub limitations: Vec<String>,
}
