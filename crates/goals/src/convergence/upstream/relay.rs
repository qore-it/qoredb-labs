//! D064 deterministic Array8 repair transport and checked partial reconstruction.
//!
//! This is an experiment boundary, not a remote trust or cryptographic security
//! mechanism. An independently supplied authorization and anchored plan are
//! checked against every transport input and final manifest verification.

#[path = "../../bin/topology-files/gf.rs"]
pub mod gf;

mod binding;
mod engine;
mod meter;
mod plan;
mod receiver;
mod validation;

pub use binding::{Partial, PartialHeader, RepairAuthorization, RepairVersion, SourcePackets};
pub use engine::{build_partial, run_route, verify_source};
pub use meter::Meter;
pub use plan::{OperatorMatrix, TrustedManifest, TrustedPlan};
pub use receiver::PartialReceiver;

use std::fmt;

pub const NODES: usize = 8;
pub const HELPERS: usize = 6;
pub const PACKETS_PER_HELPER: usize = 8;
pub const TARGET_ROWS: usize = 16;
pub const PACKET_BYTES: usize = 4096;
pub const INPUT_PACKETS: usize = HELPERS * PACKETS_PER_HELPER;

pub type Result<T> = std::result::Result<T, RelayError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayError {
    Invalid(String),
    Manifest(String),
    Operator(String),
    Unauthorized(String),
    Stale(String),
    Revoked(String),
    Duplicate(String),
    Missing(String),
    Corrupt(String),
    Aborted(String),
}

impl fmt::Display for RelayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (label, message) = match self {
            Self::Invalid(value) => ("invalid input", value),
            Self::Manifest(value) => ("manifest", value),
            Self::Operator(value) => ("operator", value),
            Self::Unauthorized(value) => ("unauthorized", value),
            Self::Stale(value) => ("stale", value),
            Self::Revoked(value) => ("revoked", value),
            Self::Duplicate(value) => ("duplicate", value),
            Self::Missing(value) => ("missing", value),
            Self::Corrupt(value) => ("corrupt", value),
            Self::Aborted(value) => ("aborted", value),
        };
        write!(formatter, "{label}: {message}")
    }
}

impl std::error::Error for RelayError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Direct,
    OneCombiner,
    SplitTwo,
}

impl Route {
    pub fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::OneCombiner => "one-combiner",
            Self::SplitTwo => "split-two",
        }
    }

    pub fn partial_count(self) -> usize {
        match self {
            Self::Direct => 0,
            Self::OneCombiner => 1,
            Self::SplitTwo => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedTarget {
    pub authorization: RepairAuthorization,
    pub rows: Vec<Vec<u8>>,
}
