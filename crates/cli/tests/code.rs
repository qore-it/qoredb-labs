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
#[path = "code/extent_support.rs"]
mod extent_support;
#[path = "code/extents.rs"]
mod extents;
#[path = "code/extents_layout.rs"]
mod extents_layout;
#[path = "code/extents_lifecycle.rs"]
mod extents_lifecycle;
#[path = "code/layout.rs"]
mod layout;
#[path = "code/lifecycle.rs"]
mod lifecycle;
#[path = "code/parsing.rs"]
mod parsing;
#[path = "code/placement.rs"]
mod placement;
#[path = "code/placement_report.rs"]
mod placement_report;
#[path = "code/reflink.rs"]
mod reflink;
#[path = "code/repair.rs"]
mod repair;
#[path = "code/report.rs"]
mod report;
#[path = "code/scrub.rs"]
mod scrub;
#[path = "code/serve.rs"]
mod serve;
#[path = "code/shards.rs"]
mod shards;
#[path = "code/support.rs"]
mod support;
#[path = "code/window.rs"]
mod window;
#[path = "code/window_lifecycle.rs"]
mod window_lifecycle;
#[path = "code/window_report.rs"]
mod window_report;
#[path = "code/window_support.rs"]
mod window_support;
