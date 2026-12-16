//! The seventeen documented `code_scrub` fields, the two cumulative work
//! records and their own invariants.
use super::{
    FIELDS, MAX_RECORD_BYTES, MEMBER_FIELDS, MEMBERS, MIN_SCRUB_MS, WORK_FIELDS, ensure, invalid,
    scrub_interval,
};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One per-slot cumulative work record: every shard the sweep checked, found
/// missing or damaged, created or repaired, read, written and read back.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberWork {
    pub checked: u64,
    pub missing: u64,
    pub damaged: u64,
    pub created: u64,
    pub repaired: u64,
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

/// The largest single coded piece the binding accepts.
const PIECE_MAX: u64 = crate::check_store::tier_code::PIECE_MAX;

impl MemberWork {
    fn check(&self, slot: usize) -> Result<(), GoalError> {
        let healed = self
            .created
            .checked_add(self.repaired)
            .ok_or_else(|| invalid("member heal count overflow"))?;
        ensure(
            healed <= self.checked
                && self.missing == self.created
                && self.damaged == self.repaired
                && self.read_bytes <= self.checked.saturating_mul(PIECE_MAX)
                && self.written_bytes <= healed.saturating_mul(PIECE_MAX)
                && self.readback_bytes >= self.written_bytes
                && self.readback_bytes <= healed.saturating_mul(PIECE_MAX),
            &format!("slot {slot} charges more work than it checked"),
        )
    }
}

/// One cumulative per-bind work record.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Work {
    pub scanned_ranges: u64,
    pub shard_bytes: u64,
    pub record_bytes: u64,
    pub route_bytes: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub members: [MemberWork; MEMBERS],
    pub work_us: u64,
    pub max_work_us: u64,
}

impl Work {
    pub(crate) fn zero(&self) -> bool {
        *self == Self::default()
    }

    /// Every invariant one cumulative record keeps. `record_bytes` counts the
    /// catalog record of each scanned range, so it is bounded by the widest
    /// legal range record rather than by any observed timing.
    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.pair_checks >= self.scanned_ranges
                && self.pair_checks <= self.scanned_ranges.saturating_mul(6)
                && self.pair_rejections <= self.pair_checks
                && self.shard_bytes <= self.scanned_ranges.saturating_mul(PIECE_MAX)
                && self.record_bytes <= self.scanned_ranges.saturating_mul(MAX_RECORD_BYTES)
                && self.max_work_us <= self.work_us
                && u128::from(self.work_us)
                    <= u128::from(self.scanned_ranges) * u128::from(self.max_work_us),
            "cumulative scrub work is out of range",
        )?;
        let idle = self.scanned_ranges == 0;
        ensure(
            idle == self.zero(),
            "a scrub without scanned ranges still charged work",
        )?;
        for (slot, member) in self.members.iter().enumerate() {
            member.check(slot)?;
        }
        let checked = self
            .members
            .iter()
            .map(|m| u128::from(m.checked))
            .sum::<u128>();
        ensure(
            (2 * u128::from(self.scanned_ranges)..=4 * u128::from(self.scanned_ranges))
                .contains(&checked)
                && self.pair_checks - self.pair_rejections == self.scanned_ranges,
            "no slot was checked for a scanned range",
        )
    }
}

/// The documented phase of one scrub bind.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Disabled,
    Idle,
    Scanning,
    Waiting,
    Returning,
    Complete,
}

/// One flat `code_scrub` reply. Every counter is cumulative since this bind.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub interval_ms: Option<u64>,
    pub phase: Phase,
    #[serde(deserialize_with = "Option::deserialize")]
    pub held_group: Option<u8>,
    pub target_through: u64,
    pub target_ranges: u64,
    pub through: u64,
    pub ranges: u64,
    pub passes: u64,
    pub verified_through: u64,
    pub verified_ranges: u64,
    pub work: Work,
    pub return_work: Work,
}

/// A prefix of sealed ranges: the range count matches the covered positions.
fn prefix(through: u64, ranges: u64, label: &str) -> Result<(), GoalError> {
    ensure(
        ranges <= through && through.div_ceil(256) <= ranges,
        &format!("the {label} prefix exceeds its head or its range count"),
    )
}

impl Status {
    pub(crate) fn parse(value: Value) -> Result<Self, GoalError> {
        let reply = Self::shape(value)?;
        reply.check()?;
        Ok(reply)
    }

    /// The documented key counts and the decoded shape, without any semantic
    /// check: callers with their own accounting validate the counters.
    pub(crate) fn shape(value: Value) -> Result<Self, GoalError> {
        let object = value
            .as_object()
            .ok_or_else(|| invalid("the reply is not an object"))?;
        if object.len() != FIELDS {
            return Err(invalid("the reply does not carry the 17 documented fields"));
        }
        for label in ["work", "return_work"] {
            let work = object
                .get(label)
                .and_then(Value::as_object)
                .ok_or_else(|| invalid(&format!("{label} is not an object")))?;
            if work.len() != WORK_FIELDS {
                return Err(invalid(&format!(
                    "{label} does not carry the 9 documented fields"
                )));
            }
            let members = work
                .get("members")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid(&format!("{label}.members is not an array")))?;
            if members.len() != MEMBERS
                || members.iter().any(|member| {
                    member.as_object().map(serde_json::Map::len) != Some(MEMBER_FIELDS)
                })
            {
                return Err(invalid(&format!(
                    "{label}.members does not carry eight documented records"
                )));
            }
        }
        serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the scrub reply shape is wrong: {error}")))
    }

    /// Every invariant any binding must keep, independent of the fixture.
    pub(crate) fn check(&self) -> Result<(), GoalError> {
        self.check_cursors()?;
        self.work.check()?;
        self.return_work.check()?;
        self.check_phase()
    }

    /// The prefix relations and the held group, without the work accounting.
    pub(crate) fn check_cursors(&self) -> Result<(), GoalError> {
        prefix(self.external_through, self.external_ranges, "external")?;
        ensure(
            self.external_through <= self.head
                && (self.external_through == 0) == (self.external_bytes == 0),
            "the external prefix exceeds the head or its byte total",
        )?;
        prefix(self.target_through, self.target_ranges, "target")?;
        prefix(self.through, self.ranges, "progress")?;
        prefix(self.verified_through, self.verified_ranges, "verified")?;
        ensure(
            self.target_through == 0 || self.external_bytes > 0,
            "a target prefix has no external bytes",
        )?;
        ensure(
            self.target_through <= self.external_through
                && self.target_ranges <= self.external_ranges
                && self.through <= self.target_through
                && self.ranges <= self.through
                && self.ranges <= self.target_ranges
                && self.verified_ranges <= self.target_ranges
                && self.verified_through <= self.target_through
                && self.verified_ranges <= self.verified_through,
            "a scrub cursor exceeds its own target or verification",
        )?;
        ensure(
            self.held_group.is_none_or(|group| group < 4),
            "the held group is not a coded group",
        )
    }

    /// The documented phase and the fields it requires.
    pub(crate) fn check_phase(&self) -> Result<(), GoalError> {
        match self.phase {
            Phase::Disabled => ensure(
                self.interval_ms.is_none()
                    && self.held_group.is_none()
                    && self.target_through == 0
                    && self.target_ranges == 0
                    && self.through == 0
                    && self.ranges == 0
                    && self.passes == 0
                    && self.verified_through == 0
                    && self.verified_ranges == 0
                    && self.work.zero()
                    && self.return_work.zero(),
                "a disabled scrub reported interval, work or coverage",
            ),
            Phase::Idle => ensure(
                self.interval_ms.is_some_and(scrub_interval)
                    && self.held_group.is_none()
                    && self.target_through == 0
                    && self.target_ranges == 0
                    && self.through == 0
                    && self.ranges == 0
                    && self.passes == 0
                    && self.verified_through == 0
                    && self.verified_ranges == 0
                    && self.work.zero()
                    && self.return_work.zero(),
                "an idle scrub reported coverage or work",
            ),
            Phase::Scanning => ensure(
                self.interval_ms.is_some_and(scrub_interval),
                "a scanning scrub has no bounded interval",
            ),
            Phase::Waiting => ensure(
                self.interval_ms.is_some_and(scrub_interval)
                    && self.held_group.is_some()
                    && self.passes == 0
                    && self.verified_through == 0
                    && self.verified_ranges == 0
                    && self.through == self.target_through
                    && self.ranges == self.target_ranges
                    && self.return_work.zero(),
                "a waiting scrub credited a prefix or left its target",
            ),
            Phase::Returning => ensure(
                self.interval_ms.is_some_and(scrub_interval)
                    && self.held_group.is_some()
                    && self.passes == 0
                    && self.verified_through == 0
                    && self.verified_ranges == 0,
                "a returning scrub credited the held group early",
            ),
            Phase::Complete => ensure(
                self.interval_ms.is_some_and(scrub_interval)
                    && self.held_group.is_some()
                    && self.passes == 1
                    && self.through == self.target_through
                    && self.ranges == self.target_ranges
                    && self.verified_through == self.target_through
                    && self.verified_ranges == self.target_ranges
                    && !self.return_work.zero(),
                "a complete scrub did not verify the whole target",
            ),
        }
    }

    /// The reply must name the store the checks opened.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(
            self.store_id == store,
            "the scrub status names another store",
        )
    }

    pub(crate) fn enabled(&self) -> bool {
        self.phase != Phase::Disabled
    }

    pub(crate) fn waiting(&self, group: u8) -> bool {
        self.phase == Phase::Waiting && self.held_group == Some(group)
    }

    pub(crate) fn complete(&self, group: u8) -> bool {
        self.phase == Phase::Complete && self.held_group == Some(group)
    }

    pub(crate) fn same_work(&self, other: &Self) -> bool {
        self.work == other.work
    }

    pub(crate) fn minimum_interval(&self) -> bool {
        self.interval_ms == Some(MIN_SCRUB_MS)
    }
}
