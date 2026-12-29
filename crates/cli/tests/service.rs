//! Black-box integration tests for `qoredb serve`: the readiness line, Unix
//! socket framing, ordinary operations, durability across lost replies and
//! kills, concurrency limits, idle handling, path safety and shutdown.

#![allow(dead_code)]

#[path = "service/compaction.rs"]
mod compaction;
#[path = "service/concurrency.rs"]
mod concurrency;
#[path = "service/frames.rs"]
mod frames;
#[path = "service/harness.rs"]
mod harness;
#[path = "service/lifecycle.rs"]
mod lifecycle;
#[path = "service/lost_reply.rs"]
mod lost_reply;
#[path = "service/maintenance.rs"]
mod maintenance;
#[path = "service/one_sale.rs"]
mod one_sale;
#[path = "service/ops_mixed.rs"]
mod ops_mixed;
#[path = "service/packing.rs"]
pub(crate) mod packing;
#[path = "service/partitions.rs"]
mod partitions;
#[path = "service/paths.rs"]
mod paths;
#[path = "service/recovery.rs"]
mod recovery;
#[path = "service/repair_tier.rs"]
mod repair_tier;
#[path = "service/session.rs"]
mod session;
#[path = "service/tier.rs"]
mod tier;
#[path = "service/tier_cache.rs"]
mod tier_cache;
#[path = "service/tier_mirror.rs"]
mod tier_mirror;
#[path = "service/tier_proofs.rs"]
mod tier_proofs;
#[path = "service/tier_reads.rs"]
mod tier_reads;
#[path = "service/tier_seed.rs"]
mod tier_seed;
#[path = "service/wire.rs"]
mod wire;
