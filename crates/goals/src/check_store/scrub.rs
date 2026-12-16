//! Automatic coded scrub: fixed-prefix sweeps, exact per-slot charges and the
//! explicit return of one held group, all derived from the sealed objects.
use qoredb_goals::GoalError;

mod charge;
mod observation;
mod report;
#[cfg(test)]
mod tests;

pub(crate) use charge::{helper_of, role_of, role_slot};
#[cfg(test)]
pub(crate) use observation::fixture;
pub(crate) use observation::{Observation, validate, validate_recorded};
pub(crate) use report::{MemberWork, Phase, Status, Work};

/// Keys in one `code_scrub` reply.
pub(crate) const FIELDS: usize = 17;
/// Keys in one cumulative work record.
pub(crate) const WORK_FIELDS: usize = 9;
/// Keys in one per-slot work record.
pub(crate) const MEMBER_FIELDS: usize = 8;
/// The eight real slot directories one coded binding keeps.
pub(crate) const MEMBERS: usize = 8;
/// The smallest and largest automatic interval the operator accepts.
pub(crate) const MIN_SCRUB_MS: u64 = 1;
pub(crate) const MAX_SCRUB_MS: u64 = 60_000;
/// One durable route marker of this fixture: the external tag and the sealed
/// and external prefix records. The store is unindexed, uncompressed and
/// carries no placement marker.
pub(crate) const ROUTE_BYTES: u64 = 4 + 76 + 76;
/// One durable catalog record for each one-position sealed range.
pub(crate) const RECORD_BYTES: u64 = 76;
/// The widest record one range may carry: 256 locator rows and their head.
pub(crate) const MAX_RECORD_BYTES: u64 = 256 * 76 + 1024;
/// Return requests a bounded run must refuse.
pub(crate) const REFUSALS: u64 = 8;
/// Refused requests of those that are also malformed.
pub(crate) const MALFORMED: u64 = 3;
/// Points answered while the scrub and its degraded binding keep serving.
pub(crate) const ANSWERS: u64 = crate::check_store::placement::RANGES * 5;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded scrub: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The interval one automatic bind requests.
pub(crate) fn scrub_interval(milliseconds: u64) -> bool {
    (MIN_SCRUB_MS..=MAX_SCRUB_MS).contains(&milliseconds)
}
