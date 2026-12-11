//! Declared input contract for one `qoredb-audit-study/v1` report.

use serde::{Deserialize, Serialize};

pub const STUDY_SCHEMA: &str = "qoredb-audit-study/v1";
pub const CLAIM_NONE: &str = "none";
pub const DEFAULT_MAX_PEAK_GROWTH: u64 = 128;

/// A JSON field that must be present but may be `null`.
///
/// A plain `Option<T>` would silently accept a missing field as `null`; this
/// newtype keeps "missing" a malformed report instead of an empty measurement.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct NullableU64(pub Option<u64>);

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NullableString(pub Option<String>);

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StudyReport {
    pub schema: String,
    pub claim: String,
    pub ok: bool,
    pub config: Config,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub initial_transactions: u64,
    pub offered_cycles: u64,
    pub ops_per_cycle: u64,
    pub audit_rows: u64,
    pub audit_interval_us: u64,
    pub repeats: Option<u64>,
    pub input_digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryMode {
    Scan,
    AllocatorSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Inline,
    Separate,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Cell {
    pub repeat: u64,
    pub recovery_mode: RecoveryMode,
    pub lane: Lane,
    pub input_digest: String,
    /// If either arm identifies its verifier, the other must match it.
    #[serde(default)]
    pub guard: Option<String>,
    pub offered_ops: u64,
    pub completed_ops: u64,
    pub committed: u64,
    pub error_count: u64,
    pub p99_ns: NullableU64,
    pub final_head: u64,
    pub oracle_ok: bool,
    pub bounded: bool,
    pub audit: Audit,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Audit {
    pub audited_through: u64,
    pub target_head: u64,
    pub pages: u64,
    pub decoded_bytes: u64,
    pub peak_lag: u64,
    pub error: NullableString,
    pub service_ns: u64,
    pub debt_age: Option<DebtAge>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct DebtAge {
    pub oldest_unverified_age_ns: NullableU64,
    pub oldest_unverified_sequence: NullableU64,
    pub peak_sampled_oldest_ns: u64,
    pub samples: u64,
    pub max_sample_gap_ns: u64,
    pub window_end_ns: u64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Limits {
    pub max_unverified: u64,
    pub min_p99_gain_permille: u64,
    pub max_peak_growth: u64,
    pub debt_tolerance: u64,
    pub max_sampled_debt_age_ms: Option<u64>,
}
