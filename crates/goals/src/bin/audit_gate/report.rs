//! Stable JSON verdict shape.

use serde::Serialize;

use super::compare::{Decision, Disposition, ModeSummary, PairReport};
use super::types::{Config, Limits};

pub const GATE_SCHEMA: &str = "qoredb-audit-gate/v1";
pub const GATE_CLAIM: &str = "none";
pub const GATE_SCOPE: &str = "declared_study_evidence_only";
pub const LIMITATIONS: [&str; 3] = [
    "checks only the declared fields of one qoredb-audit-study/v1 report; it runs no engine workload",
    "does not qualify the multi-PB baseline, adopt a production gate, or grant adoption authority",
    "a select verdict is scoped to the supplied repeats, input geometry and operator bounds",
];

#[derive(Debug, Serialize)]
pub struct RunnerReport {
    pub schema: String,
    pub claim: String,
    pub ok: bool,
}

#[derive(Debug, Serialize)]
pub struct GateOutput {
    pub schema: &'static str,
    pub status: Decision,
    pub disposition: Disposition,
    pub claim: &'static str,
    pub scope: &'static str,
    pub report_digest: String,
    pub limits: Limits,
    pub runner: RunnerReport,
    pub config: Config,
    pub pairs: Vec<PairReport>,
    pub summaries: Vec<ModeSummary>,
    pub diagnostics: Vec<String>,
    pub limitations: Vec<&'static str>,
}
