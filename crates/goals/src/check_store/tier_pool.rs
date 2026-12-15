//! Rotated triplicate pool: three copies of each externally routed object,
//! one in each of three distinct pairs of eight caller-provisioned slot
//! directories. Two pairs may disappear without removing every copy.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The eight real subdirectories the caller must provision.
pub(crate) const MEMBERS: u8 = 8;
/// Slot pairs; the first-initial pair is `digest[0] % PAIRS`.
pub(crate) const PAIRS: u8 = 4;
/// Copies of every referenced object.
pub(crate) const REPLICAS: u8 = 3;
/// Offline page bounds of `repair-pool`.
#[cfg(test)]
pub(crate) const PAGE_DEFAULT: u64 = 32;
pub(crate) const PAGE_MAX: u64 = 256;
#[cfg(test)]
pub(crate) const PAGE_MIN: u64 = 1;

/// The initial pair of one content digest.
pub(crate) fn pair(digest: &[u8; 32]) -> u8 {
    digest[0] % PAIRS
}

/// The actual slot for one pair: `2*pair + ((digest[1] >> pair) & 1)`.
pub(crate) fn slot(digest: &[u8; 32], pair: u8) -> u8 {
    pair.saturating_mul(2) + ((digest[1] >> pair) & 1)
}

/// The three assigned slots in selection order.
pub(crate) fn slots(digest: &[u8; 32]) -> [u8; 3] {
    let first = pair(digest);
    [0, 1, 2].map(|step| slot(digest, (first + step) % PAIRS))
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent rotated triplicate pool: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn prefix(
    head: u64,
    external_through: u64,
    external_ranges: u64,
    external_bytes: u64,
) -> Result<(), GoalError> {
    ensure(
        external_through <= head
            && external_ranges <= external_through
            && external_through.div_ceil(256) <= external_ranges
            && (external_through == 0) == (external_bytes == 0),
        "the external prefix exceeds the head or its range count",
    )
}

/// One flat `tier_pool` reply. All counters are since this bind; startup
/// provisioning is excluded.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub available_mask: u8,
    pub replicas: u8,
    pub read_attempts: u64,
    pub verified_reads: u64,
    pub missing: u64,
    pub corrupt: u64,
    pub failovers: u64,
    pub read_bytes: u64,
    pub rejected_bytes: u64,
    pub created: u64,
    pub reused: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("reply is not an object"))?
            .len();
        if fields != 19 {
            return Err(invalid("reply does not carry the 19 documented fields"));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        prefix(
            self.head,
            self.external_through,
            self.external_ranges,
            self.external_bytes,
        )?;
        let counters = [
            self.read_attempts,
            self.verified_reads,
            self.missing,
            self.corrupt,
            self.failovers,
            self.read_bytes,
            self.rejected_bytes,
            self.created,
            self.reused,
            self.written_bytes,
            self.readback_bytes,
        ];
        if !self.enabled {
            return ensure(
                self.available_mask == 0 && self.replicas == 0 && counters.iter().all(|n| *n == 0),
                "a disabled pool reported replica state",
            );
        }
        ensure(
            self.replicas == REPLICAS
                && (0..PAIRS)
                    .filter(|p| (self.available_mask >> (2 * p)) & 3 == 3)
                    .count()
                    >= 2,
            "the available slots or replica count are out of range",
        )?;
        let bad = self
            .missing
            .checked_add(self.corrupt)
            .ok_or_else(|| invalid("attempts overflow"))?;
        ensure(
            self.verified_reads.checked_add(bad) == Some(self.read_attempts)
                && self.failovers <= self.verified_reads
                && self.failovers <= bad
                && bad <= self.failovers.saturating_mul(2),
            "read attempts, failures and failovers disagree",
        )?;
        ensure(
            self.rejected_bytes <= self.corrupt.saturating_mul(self.external_bytes)
                && (self.verified_reads == 0) == (self.read_bytes == 0)
                && self.read_bytes <= self.read_attempts.saturating_mul(self.external_bytes)
                && self
                    .read_bytes
                    .checked_sub(self.rejected_bytes)
                    .is_some_and(|n| n >= self.verified_reads),
            "read bytes do not include rejected attempts exactly once",
        )?;
        // The current transfer can have staged copies before it publishes the locator.
        let copies = self
            .created
            .checked_add(self.reused)
            .ok_or_else(|| invalid("copy count overflow"))?;
        ensure(
            copies
                <= self
                    .external_ranges
                    .saturating_add(1)
                    .saturating_mul(u64::from(REPLICAS))
                && self.written_bytes <= self.created.saturating_mul(9 * 1024 * 1024)
                && self.readback_bytes >= self.written_bytes
                && self.readback_bytes <= copies.saturating_mul(9 * 1024 * 1024)
                && (self.created == 0) == (self.written_bytes == 0)
                && (self.reused == 0) == (self.readback_bytes == self.written_bytes),
            "copy creation or its write and read-back charges disagree",
        )
    }

    /// The reply must name the store the checks opened.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(self.store_id == store, "pool status names another store")
    }

    /// Every assigned slot of the pool is present.
    pub(crate) fn whole(&self) -> Result<(), GoalError> {
        ensure(
            self.enabled && self.available_mask == 0xff && self.replicas == REPLICAS,
            "a complete pool does not report eight slots and three replicas",
        )
    }
}

/// One slot directory's share of an offline `repair-pool` page.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    /// Copies probed; at most one per selected object.
    pub checked: u64,
    pub missing: u64,
    pub damaged: u64,
    /// A missing copy that this page created, even when rebuilt from a donor.
    pub created: u64,
    /// A corrupt copy this page rewrote.
    pub repaired: u64,
    /// Bytes read to verify or rebuild, excluding read-back; same-length
    /// corrupt attempts are included.
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Member {
    fn check(&self, selected_ranges: u64, selected_bytes: u64) -> Result<(), GoalError> {
        ensure(
            self.checked <= selected_ranges
                && self
                    .missing
                    .checked_add(self.damaged)
                    .is_some_and(|bad| bad <= self.checked)
                && self.created <= self.missing
                && self.repaired <= self.damaged,
            "slot probes exceed the selected ranges or its own findings",
        )?;
        ensure(
            (self.created + self.repaired == 0) == (self.readback_bytes == 0)
                && self.readback_bytes >= self.written_bytes
                && self.readback_bytes <= selected_bytes
                && self.read_bytes <= selected_bytes
                && (self.checked > self.missing || self.read_bytes == 0)
                && (self.checked == self.missing + self.damaged || self.read_bytes > 0),
            "slot reads, writes and read-backs disagree",
        )
    }
}

/// One flat offline `repair-pool` page. `next` continues at `through` until the
/// page finished the external prefix.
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
    pub member: Option<u8>,
    pub scanned_ranges: u64,
    pub selected_ranges: u64,
    pub selected_bytes: u64,
    pub source_read_bytes: u64,
    pub members: [Member; 8],
    /// Prior loads plus all non-target reads on a balanced page.
    #[serde(default)]
    pub donor_load: Option<[u64; 8]>,
}

impl Repair {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        Self::parse_fields(value, false)
    }

    /// A `--donors balanced` page carries the flat 15th `donor_load`.
    pub(crate) fn parse_balanced(value: serde_json::Value) -> Result<Self, GoalError> {
        Self::parse_fields(value, true)
    }

    fn parse_fields(value: serde_json::Value, balanced: bool) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("repair reply is not an object"))?
            .len();
        if fields != if balanced { 15 } else { 14 }
            || value.get("donor_load").is_some() != balanced
            || value.get("next").is_none()
            || value.get("member").is_none()
        {
            return Err(invalid(if balanced {
                "balanced repair reply does not carry the 15 documented fields"
            } else {
                "repair reply does not carry the 14 documented fields"
            }));
        }
        let repair: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("repair reply shape is wrong: {error}")))?;
        ensure(
            repair.donor_load.is_some() == balanced && (!balanced || repair.member.is_some()),
            "donor loads are present on the wrong repair page",
        )?;
        repair.check()?;
        Ok(repair)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        prefix(
            self.head,
            self.external_through,
            self.external_ranges,
            self.external_bytes,
        )?;
        ensure(
            self.after <= self.through && self.through <= self.external_through,
            "the page range is outside the external prefix",
        )?;
        ensure(
            self.member.is_none_or(|member| member < MEMBERS),
            "the selected slot is outside the eight members",
        )?;
        ensure(
            self.scanned_ranges <= PAGE_MAX.min(self.external_ranges)
                && self.scanned_ranges <= self.through - self.after
                && (self.scanned_ranges > 0 || self.next.is_none())
                && self.selected_ranges <= self.scanned_ranges
                && (self.through - self.after).div_ceil(256) <= self.scanned_ranges
                && (self.scanned_ranges == 0) == (self.after == self.through),
            "the page scans more than 256 ranges or more than its positions",
        )?;
        ensure(
            (self.selected_ranges == 0) == (self.selected_bytes == 0)
                && self.selected_bytes >= self.selected_ranges
                && self.selected_bytes <= self.selected_ranges.saturating_mul(9 * 1024 * 1024)
                && self.selected_bytes <= self.external_bytes
                && (self.source_read_bytes == 0
                    || (self.member.is_none() && self.source_read_bytes == self.selected_bytes)),
            "the selected objects and their bytes disagree",
        )?;
        ensure(
            match self.next {
                Some(next) => next == self.through && self.through < self.external_through,
                None => self.through == self.external_through,
            },
            "the continuation is not the page endpoint",
        )?;
        let mut totals = [0u64; 4];
        for (index, member) in self.members.iter().enumerate() {
            member.check(self.selected_ranges, self.selected_bytes)?;
            let target = self.member.is_none_or(|i| i as usize == index);
            ensure(
                if target {
                    member.created == member.missing && member.repaired == member.damaged
                } else {
                    member.created == 0 && member.repaired == 0
                },
                "repairs do not match the targeted slots",
            )?;
            let work = member
                .created
                .checked_add(member.repaired)
                .ok_or_else(|| invalid("repair totals overflow"))?;
            for (slot, value) in [
                member.checked,
                work,
                member.written_bytes,
                member.readback_bytes,
            ]
            .into_iter()
            .enumerate()
            {
                totals[slot] = totals[slot]
                    .checked_add(value)
                    .ok_or_else(|| invalid("repair totals overflow"))?;
            }
        }
        let [checked, work, written, readback] = totals;
        if let Some(i) = self.member {
            let target = self.members[i as usize];
            ensure(
                target.checked == self.selected_ranges
                    && checked >= self.selected_ranges + work
                    && checked <= self.selected_ranges + 2 * work,
                "wrong number of target or donor probes",
            )?;
        } else {
            ensure(
                self.selected_ranges == self.scanned_ranges && checked == self.selected_ranges * 3,
                "full scrub did not examine every replica",
            )?;
        }
        ensure(
            checked <= self.selected_ranges.saturating_mul(u64::from(REPLICAS))
                && work <= checked
                && written <= self.selected_bytes.saturating_mul(u64::from(REPLICAS))
                && readback >= written,
            "members exceed the selected objects or their charges",
        )
    }

    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(self.store_id == store, "repair page names another store")
    }

    /// Bytes read to verify or rebuild, excluding read-back.
    pub(crate) fn read_bytes_total(&self) -> u64 {
        self.members.iter().map(|member| member.read_bytes).sum()
    }

    /// Bytes re-read from the copies this page wrote.
    pub(crate) fn readback_bytes_total(&self) -> u64 {
        self.members
            .iter()
            .map(|member| member.readback_bytes)
            .sum()
    }
}

mod observation;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use observation::fixture;
pub(crate) use observation::{Observation, validate, validate_recorded};

/// The page width bound of the offline command.
#[cfg(test)]
pub(crate) fn page(checked: u64) -> bool {
    (PAGE_MIN..=PAGE_MAX).contains(&checked)
}
