//! Opt-in grouped extents over the coded groups: contiguous sealed ranges are
//! concatenated per slot into one immutable physical file, every range keeps a
//! permanent reference and proof record, and the automatic scrub may check a
//! bounded batch of those files with bounded parallel lanes.
use qoredb_goals::GoalError;

pub(crate) mod charge;
mod observation;
mod report;
#[cfg(test)]
mod tests;

pub(crate) use crate::check_store::scrub::Phase;
pub(crate) use charge::Sheet;
pub(crate) use observation::{ANSWERS, Observation, STATUSES, validate, validate_recorded};
pub(crate) use report::{Layout, Workers};
#[cfg(test)]
pub(crate) use tests::fixture;

/// The grouped width the v23 checks request and verify on the shared fixture.
pub(crate) const WIDTH: u64 = 5;
/// The smallest and largest grouped width the operator accepts.
pub(crate) const MIN_WIDTH: u64 = 2;
pub(crate) const MAX_WIDTH: u64 = 256;
/// The batch and lane counts the parallel probe requests.
pub(crate) const BATCH: u64 = 2;
pub(crate) const LANES: u64 = 2;
/// The interval the scrub probes request, long enough that the gap between
/// two complete sweeps is observable on one host.
pub(crate) const INTERVAL_MS: u64 = 25;
/// One durable extent marker.
pub(crate) const MARKER_BYTES: u64 = 64;
/// The durable extent directory read beside that marker.
pub(crate) const DIRECTORY_BYTES: u64 = 232;
/// What one sweep-start or sweep-end route read costs.
pub(crate) const ROUTE_BYTES: u64 = MARKER_BYTES + DIRECTORY_BYTES;
/// The catalog reference every one-position range carries.
pub(crate) const REFERENCE_BYTES: u64 = 76;
/// The permanent proof and index record of one automatically indexed range.
pub(crate) const INDEX_BYTES: u64 = 76 + 116 + 36;
/// One physical file per occupied slot of one extent.
pub(crate) const FILES_PER_EXTENT: u64 = 8;
/// The group whose files are removed while both replacement directories stay.
pub(crate) const EMPTIED: u8 = 1;
/// The group whose two slot directories are hidden before the bind.
pub(crate) const HELD: u8 = 3;
/// Refused serve lines of the admission probe.
pub(crate) const REFUSALS: u64 = 8;
/// Refused lines of those that are also malformed.
pub(crate) const MALFORMED: u64 = 4;
/// Serve lines refused for conflicting with the durable width.
pub(crate) const CONFLICTS: u64 = 2;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent grouped extents: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The width the operator accepts.
pub(crate) fn width(value: u64) -> bool {
    (MIN_WIDTH..=MAX_WIDTH).contains(&value)
}

/// The batch the operator accepts.
pub(crate) fn batch(value: u64) -> bool {
    (1..=MAX_WIDTH).contains(&value)
}

/// The lanes one bounded wakeup may keep live.
pub(crate) fn lanes(batch: u64, value: u64) -> bool {
    (1..=batch.min(crate::bench_server::protocol::MAX_SCRUB_LANES as u64)).contains(&value)
}
