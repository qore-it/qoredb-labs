//! Black-box tests for the systematic (4,2) coded pool: strict flag validation,
//! serve readiness, healthy creation and restart, paused degraded bindings,
//! real shard reconstruction and recovery, and a self-contained backup.

#![allow(dead_code)]

#[path = "service/harness.rs"]
mod harness;
#[path = "service/tier_seed.rs"]
mod tier_seed;
#[path = "service/wire.rs"]
mod wire;

#[path = "code/degraded.rs"]
mod degraded;
#[path = "code/lifecycle.rs"]
mod lifecycle;
#[path = "code/parsing.rs"]
mod parsing;
#[path = "code/repair.rs"]
mod repair;
#[path = "code/report.rs"]
mod report;
#[path = "code/serve.rs"]
mod serve;
#[path = "code/shards.rs"]
mod shards;
#[path = "code/support.rs"]
mod support;
