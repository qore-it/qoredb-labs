//! Retrieval-pilot infrastructure: frozen input-side packets, exact references,
//! audited training outcomes and a bounded paired scorer.
//!
//! The producer never runs a model, a reference oracle or candidate output. It
//! reads operator-written cases, corpus notes and oracle answers, and writes
//! deterministic task sheets plus operator-private references and manifests.

mod audit;
mod flow;
mod packet;
mod rank;
mod types;
mod validate;

pub use audit::{AuditCheck, AuditReport, audit_build, audit_pair};
pub use flow::{context_for, outcomes_from_evidence, score_arms, utility_from_outcomes};
pub use packet::{PilotBuild, build_arm};
pub use rank::{select_baseline, select_utility};
pub use types::*;
pub use validate::*;
