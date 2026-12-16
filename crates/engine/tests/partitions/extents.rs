//! Service checks for immutable per-slot coded extents.
//!
//! Each populated slot holds one `<64hex>.qex` file per extent: the exact
//! concatenation of that slot's half-shards for contiguous sealed ranges, with
//! no header, one durable 76-byte reference per range, and frame proofs
//! installed by the grouped transfer itself.
#[path = "extents/damage.rs"]
mod damage;
#[path = "extents/degraded.rs"]
mod degraded;
#[path = "extents/growth.rs"]
mod growth;
#[path = "extents/layout.rs"]
mod layout;
#[path = "extents/reads.rs"]
mod reads;
#[path = "extents/repair.rs"]
mod repair;
#[path = "extents/scrub.rs"]
mod scrub;
#[path = "extents/support.rs"]
mod support;
