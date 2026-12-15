//! Black-box tests for the rotated triple pool: strict flag validation, serve
//! readiness, healthy creation, degraded bindings and reads, self-contained
//! backup and the offline `repair-pool` command.

#![allow(dead_code)]

#[path = "service/harness.rs"]
mod harness;
#[path = "service/tier_seed.rs"]
mod tier_seed;
#[path = "service/wire.rs"]
mod wire;

#[path = "pool/balanced.rs"]
mod balanced;
#[path = "pool/degraded.rs"]
mod degraded;
#[path = "pool/lifecycle.rs"]
mod lifecycle;
#[path = "pool/parsing.rs"]
mod parsing;
#[path = "pool/repair.rs"]
mod repair;
#[path = "pool/support.rs"]
mod support;
#[path = "pool/validation.rs"]
mod validation;
