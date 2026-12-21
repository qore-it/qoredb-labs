//! Independent, goal-driven optimisation for QoreDB and reusable domains.
//!
//! The portable core has three separated roles:
//! - a model may nominate an architecture contrast or a research method
//!   change and name its evidence plan;
//! - an audited runner produces [`evidence::Evidence`] observations and labels;
//! - a declarative [`gate::GateSpec`] decides Missing / Refuted / Eligible per
//!   requirement, and [`compare`] promotes a challenger only on fresh holdout
//!   evidence without safety, cost or comparison regressions.
//!
//! [`canonical`] hashes bind one serialized byte string. They are not signatures,
//! attestations, or proof of human review, and this crate makes no cryptographic
//! trust claim. The QoreDB checklist is data in [`qoredb`], not engine code.

pub mod archive;
pub mod canonical;
pub mod compare;
pub mod convergence;
pub mod coupled;
pub mod discovery;
pub mod edge;
pub mod edge_space;
pub mod envelope;
pub mod evidence;
pub mod frontier_space;
pub mod gate;
mod gate_eval;
pub mod gate_space;
pub mod ingress;
pub mod memory;
pub mod model;
pub mod operational;
pub mod order;
pub mod prefix_space;
pub mod profile;
pub mod qoredb;
pub mod read_space;
pub mod reasoning;
pub mod registry;
pub mod release;
pub mod release_space;
pub mod repair_space;
pub mod replay;
pub mod retrieval_pilot;
pub mod retrieval_repeat;
pub mod round;
pub mod select_space;
pub mod splice;
pub mod synthesis;
pub mod temporal;
pub mod tournament;
pub mod weave;
pub mod weave_space;

use std::fmt;

pub use archive::{Archive, ArchiveEntry, Champion, RoundRun, SeedRun};
pub use compare::{
    ComparisonReport, Decision, PromotionPolicy, RoundContext, VERIFIED_CASE_FRACTION, Violation,
    compare, decide,
};
pub use evidence::{
    Accounting, Bound, BoundDirection, Boundary, ColdState, Coverage, Dataset, DatasetSemantics,
    Environment, Evidence, Holdout, Integrity, LabelSource, LabeledCase, Metric, OutcomeAccounting,
    RunMode, Runner, SafetyCheck, SourceKind, SuiteReport, Verification, runner_label,
};
pub use gate::{
    Assessment, AssessmentOutcome, CheckResult, CheckRule, CheckStatus, GateCheck, GateSpec,
    evaluate,
};
pub use memory::{RetrievalAdvice, retrieval_memory};
pub use model::{
    ArchitectureChange, Direction, ModelIdentity, Nomination, PolicyChange, PredictedEffect,
    TaskKey,
};
pub use profile::{Profile, research_profile};
pub use qoredb::{FLOOR_LOGICAL_RETAINED_BYTES, QOREDB_DOMAIN, qoredb_gate, qoredb_policy};
pub use replay::{
    CandidateIdentity, OracleIdentity, ReplayAnswer, ReplayAnswers, ReplayCase, ReplayContext,
    ReplayReference, ReplayReport, ReplayVerification, verify_replay,
};
pub use round::{RoundEvaluation, evaluate_round, run_round, seed};

#[derive(Debug)]
pub enum GoalError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Invalid(String),
    NotFound(String),
}

impl fmt::Display for GoalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "I/O error: {error}"),
            Self::Json(error) => write!(formatter, "JSON error: {error}"),
            Self::Invalid(message) => write!(formatter, "{message}"),
            Self::NotFound(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for GoalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Invalid(_) | Self::NotFound(_) => None,
        }
    }
}

impl From<std::io::Error> for GoalError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for GoalError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
