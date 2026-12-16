//! Black-box checks for online sealed range partitioning of the ordinary store.
#[path = "partitions/automatic.rs"]
mod automatic;
#[path = "partitions/branches.rs"]
mod branches;
#[path = "partitions/cache.rs"]
mod cache;
#[path = "partitions/code.rs"]
mod code;
#[path = "partitions/compact.rs"]
mod compact;
#[path = "partitions/delivery.rs"]
mod delivery;
#[path = "partitions/extents.rs"]
mod extents;
#[path = "partitions/frame_reads.rs"]
mod frame_reads;
#[path = "partitions/index.rs"]
mod index;
#[path = "partitions/mirror.rs"]
mod mirror;
#[path = "partitions/packing.rs"]
mod packing;
#[path = "partitions/pins.rs"]
mod pins;
#[path = "partitions/placement.rs"]
mod placement;
#[path = "partitions/planner.rs"]
mod planner;
#[path = "partitions/policy.rs"]
mod policy;
#[path = "partitions/pool.rs"]
mod pool;
#[path = "partitions/scrub.rs"]
mod scrub;
#[path = "partitions/support.rs"]
mod support;
#[path = "partitions/tier.rs"]
mod tier;
#[path = "partitions/transactions.rs"]
mod transactions;
