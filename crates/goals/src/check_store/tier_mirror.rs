//! Second-copy protection of the externally routed prefix: a mirror sweep
//! verifies both copies, renews a missing or damaged one from the verified
//! donor and records the exact bytes it read, wrote and re-read.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// One interval used by the checks so a single immediate sweep is observable.
pub(crate) const MIRROR_MS: u64 = 60_000;
/// A repeat interval used to observe further healthy complete sweeps.
pub(crate) const REPEAT_MS: u64 = 25;
/// The default page bounds of the offline `repair-tier` command.
#[cfg(test)]
pub(crate) const PAGE_DEFAULT: u64 = 32;
pub(crate) const PAGE_MAX: u64 = 256;
/// The offline page width used to observe one bounded range per call.
#[cfg(test)]
pub(crate) const PAGE_MIN: u64 = 1;

mod observation;

#[cfg(test)]
pub(crate) use observation::fixture;
pub(crate) use observation::{Observation, validate};

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    frame: Option<super::tier_read::Observation>,
    mirror: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("tier.mirror_audit"), mirror)?;
    if let Some(o) = mirror {
        ensure(
            super::runner::service::MIRROR_CHECKS
                .iter()
                .all(|id| passed(id))
                && passed("tier.cache_damage")
                && frame.is_some_and(|f| {
                    f.partial_bytes == o.first_range_bytes
                        && f.partial_bytes.checked_add(f.backfill_bytes) == Some(o.external_bytes)
                }),
            "protection evidence disagrees with its checks or frame inventory",
        )?;
    }
    Ok(())
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent tier mirror protection: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn prefix(through: u64, ranges: u64, external_through: u64, external_ranges: u64) -> bool {
    through <= external_through
        && ranges <= external_ranges
        && ranges <= through
        && (through == 0) == (ranges == 0)
        && (through == external_through) == (ranges == external_ranges)
}

/// One flat `tier_mirror` reply. All counters are since this bind; the
/// protected prefix is the high water published by completed verification.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub options: Option<crate::bench_server::protocol::Mirror>,
    pub through: u64,
    pub ranges: u64,
    pub bytes: u64,
    pub passes: u64,
    pub pending: bool,
    pub limited: bool,
    pub checked_ranges: u64,
    pub primary_read_bytes: u64,
    pub mirror_read_bytes: u64,
    pub written_bytes: u64,
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
    pub work_us: u64,
    pub max_work_us: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("reply is not an object"))?
            .len();
        if fields != 21 {
            return Err(invalid("reply does not carry the 21 documented fields"));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges,
            "the external prefix exceeds the head or its range count",
        )?;
        ensure(
            prefix(
                self.through,
                self.ranges,
                self.external_through,
                self.external_ranges,
            ) && self.bytes <= self.external_bytes
                && (self.through == self.external_through) == (self.bytes == self.external_bytes)
                && (self.through != 0 || self.bytes == 0),
            "the protected prefix, ranges or bytes disagree",
        )?;
        let Some(options) = self.options else {
            return ensure(
                self.through == 0
                    && self.ranges == 0
                    && self.bytes == 0
                    && self.passes == 0
                    && !self.pending
                    && !self.limited
                    && self.checked_ranges == 0
                    && self.primary_read_bytes == 0
                    && self.mirror_read_bytes == 0
                    && self.written_bytes == 0
                    && self.created == 0
                    && self.repaired_primary == 0
                    && self.repaired_mirror == 0
                    && self.work_us == 0
                    && self.max_work_us == 0,
                "a disabled mirror reported protection state",
            );
        };
        ensure(
            (crate::bench_server::protocol::MIN_MIRROR_MS
                ..=crate::bench_server::protocol::MAX_MIRROR_MS)
                .contains(&options.interval_ms)
                && options.max_bytes > 0,
            "the mirror interval or prefix cap is out of range",
        )?;
        ensure(
            self.bytes <= options.max_bytes,
            "the protected bytes exceed the prefix cap",
        )?;
        ensure(
            self.pending == (self.through < self.external_through),
            "the pending flag contradicts the protected prefix",
        )?;
        ensure(
            !self.limited
                || (self.through < self.external_through
                    && options.max_bytes < self.external_bytes),
            "a limited bind claims the whole prefix",
        )?;
        ensure(
            self.external_through == 0 || self.through != self.external_through || self.passes >= 1,
            "a complete protected prefix was published without a successful sweep",
        )?;
        let repairs = self
            .created
            .checked_add(self.repaired_primary)
            .and_then(|n| n.checked_add(self.repaired_mirror));
        ensure(
            repairs.is_some_and(|n| n <= self.checked_ranges)
                && self.ranges <= self.checked_ranges
                && self.passes <= self.checked_ranges
                && (self.checked_ranges == 0) == (self.ranges == 0)
                && (self.checked_ranges == 0) == (self.primary_read_bytes == 0)
                && (self.checked_ranges == 0) == (self.mirror_read_bytes == 0)
                && self.primary_read_bytes >= self.bytes
                && self.mirror_read_bytes >= self.bytes
                && self.written_bytes <= self.primary_read_bytes.min(self.mirror_read_bytes)
                && (self.written_bytes == 0 || repairs != Some(0)),
            "repair counts exceed the checked ranges or disagree with the writes",
        )?;
        ensure(
            (self.checked_ranges == 0) == (self.work_us == 0)
                && self.max_work_us <= self.work_us
                && (self.checked_ranges == 0
                    || self
                        .max_work_us
                        .checked_mul(self.checked_ranges)
                        .is_some_and(|bound| self.work_us <= bound)),
            "sweep timings are inconsistent",
        )
    }

    /// The protected range count must stay bounded by the routed prefix.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(self.store_id == store, "mirror status names another store")
    }
}

/// One flat offline `repair-tier` page. `next` continues at `through` until
/// the page finished the whole external prefix.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Repair {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub after: u64,
    pub through: u64,
    pub next: Option<u64>,
    pub checked_ranges: u64,
    pub primary_read_bytes: u64,
    pub mirror_read_bytes: u64,
    pub written_bytes: u64,
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
}

impl Repair {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("repair reply is not an object"))?
            .len();
        if fields != 15 {
            return Err(invalid(
                "repair reply does not carry the 15 documented fields",
            ));
        }
        let repair: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("repair reply shape is wrong: {error}")))?;
        repair.check()?;
        Ok(repair)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges,
            "the offline external prefix exceeds the head",
        )?;
        ensure(
            self.after <= self.through && self.through <= self.external_through,
            "the page range is outside the external prefix",
        )?;
        ensure(
            self.checked_ranges <= PAGE_MAX.min(self.external_ranges)
                && (self.through - self.after).div_ceil(256) <= self.checked_ranges
                && (self.checked_ranges > 0 || self.next.is_none())
                && self.checked_ranges <= self.through - self.after,
            "the page checks more than 256 ranges or more ranges than positions",
        )?;
        ensure(
            (self.checked_ranges == 0) == (self.after == self.through),
            "the page boundary and the checked range count disagree",
        )?;
        ensure(
            match self.next {
                Some(next) => next == self.through && self.through < self.external_through,
                None => self.through == self.external_through,
            },
            "the continuation is not the page endpoint",
        )?;
        let repairs = self
            .created
            .checked_add(self.repaired_primary)
            .and_then(|n| n.checked_add(self.repaired_mirror));
        ensure(
            repairs.is_some_and(|n| n <= self.checked_ranges)
                && (self.written_bytes == 0 || repairs != Some(0))
                && self.written_bytes <= self.primary_read_bytes.min(self.mirror_read_bytes)
                && self.written_bytes <= self.external_bytes
                && (self.checked_ranges == 0) == (self.primary_read_bytes == 0)
                && (self.checked_ranges == 0) == (self.mirror_read_bytes == 0),
            "repair counts exceed the page or disagree with its writes",
        )
    }
}

/// The page boundary must be zero or an external range endpoint.
#[cfg(test)]
pub(crate) fn endpoint(after: u64, through: u64) -> bool {
    after == 0 || after == through
}

#[cfg(test)]
mod tests;
