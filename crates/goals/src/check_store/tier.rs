//! External placement accounting. Sealed totals include local ranges.
use crate::bench_server::placement::directory;
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use crate::bench_server::protocol::Tier;

pub(super) const SEALED: u64 = 12;
pub(super) const ROWS: usize = 3;
pub(super) const SEALED_RANGES: u64 = SEALED / ROWS as u64;
pub(super) const FIRST: u64 = ROWS as u64;
pub(super) const LIVE: u64 = 3;
pub(super) const PARKED_HEAD: u64 = SEALED + LIVE;
pub(super) const RESUMED_HEAD: u64 = PARKED_HEAD + LIVE;
pub(super) const PARKED_MS: u64 = 60_000;
pub(super) const FAST_MS: u64 = 1;
pub(super) const LOCATOR_BYTES: u64 = 76;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent external placement accounting: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// Locator bytes for `ranges` externally routed ranges.
pub(crate) fn locator(ranges: u64) -> Option<u64> {
    ranges.checked_mul(LOCATOR_BYTES)
}

/// The ten durable fields printed by `status ROOT --tier --tier-dir DIR`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Durable {
    pub store_id: [u8; 16],
    pub head: u64,
    pub sealed_through: u64,
    pub sealed_partitions: u64,
    pub through: u64,
    pub partitions: u64,
    pub frame_bytes: u64,
    pub directory_bytes: u64,
    pub file_bytes: u64,
    pub locator_bytes: u64,
}

impl Durable {
    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.through <= self.sealed_through
                && self.sealed_through <= self.head
                && self.partitions <= self.sealed_partitions
                && self.partitions <= self.through
                && self.through.div_ceil(256) <= self.partitions
                && self.sealed_partitions <= self.sealed_through
                && self.sealed_through.div_ceil(256) <= self.sealed_partitions
                && (self.through == self.sealed_through)
                    == (self.partitions == self.sealed_partitions)
                && self.frame_bytes >= self.through
                && (self.frame_bytes == 0) == (self.through == 0)
                && directory(self.through, self.partitions) == Some(self.directory_bytes)
                && Some(self.file_bytes) == self.frame_bytes.checked_add(self.directory_bytes)
                && locator(self.partitions) == Some(self.locator_bytes),
            "prefix, range or byte totals disagree",
        )
    }

    /// A restored or un-routed store holds every sealed range locally.
    pub(crate) fn local(&self) -> Result<(), GoalError> {
        self.check()?;
        ensure(
            self.through == 0
                && self.partitions == 0
                && self.frame_bytes == 0
                && self.directory_bytes == 0
                && self.file_bytes == 0
                && self.locator_bytes == 0,
            "the recorded prefix is not fully local",
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub sealed_through: u64,
    pub sealed_partitions: u64,
    pub through: u64,
    pub partitions: u64,
    pub frame_bytes: u64,
    pub directory_bytes: u64,
    pub file_bytes: u64,
    pub locator_bytes: u64,
    pub options: Option<Tier>,
    pub pending: bool,
    pub moves: u64,
    pub moved_transactions: u64,
    pub written_bytes: u64,
    pub reused_bytes: u64,
    pub object_reads: u64,
    pub object_read_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        if value.get("options").is_none() {
            return Err(invalid("reply has no movement options"));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn durable(&self) -> Durable {
        Durable {
            store_id: self.store_id,
            head: self.head,
            sealed_through: self.sealed_through,
            sealed_partitions: self.sealed_partitions,
            through: self.through,
            partitions: self.partitions,
            frame_bytes: self.frame_bytes,
            directory_bytes: self.directory_bytes,
            file_bytes: self.file_bytes,
            locator_bytes: self.locator_bytes,
        }
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        self.durable().check()?;
        ensure(
            (self.object_reads == 0) == (self.object_read_bytes == 0)
                && self.object_reads <= self.object_read_bytes
                && self.object_read_bytes <= self.object_reads.saturating_mul(self.file_bytes),
            "unaccounted tier reads",
        )?;
        ensure(
            self.options.is_none_or(|options| {
                (1..=crate::bench_server::protocol::MAX_TIER_MS).contains(&options.interval_ms)
            }),
            "tier interval is out of range",
        )?;
        ensure(
            self.pending
                == self.options.is_some_and(|options| {
                    !options.paused && self.partitions < self.sealed_partitions
                }),
            "pending flag contradicts the options and missing ranges",
        )?;
        if self.moves == 0 {
            return ensure(
                [
                    self.moved_transactions,
                    self.written_bytes,
                    self.reused_bytes,
                    self.prepare_us,
                    self.writer_us,
                    self.max_writer_us,
                ]
                .iter()
                .all(|value| *value == 0),
                "movement counters exist without a batch",
            );
        }
        let Some(copied) = self.written_bytes.checked_add(self.reused_bytes) else {
            return Err(invalid("overflow in transferred bytes"));
        };
        ensure(
            self.options.is_some_and(|p| !p.paused)
                && self.moves <= self.partitions
                && self.moves <= self.moved_transactions
                && self.moved_transactions <= self.through
                && (1..=self.file_bytes).contains(&copied)
                && (self.moves == self.partitions) == (copied == self.file_bytes)
                && (self.moves == self.partitions) == (self.moved_transactions == self.through)
                && self.max_writer_us <= self.writer_us
                && self.writer_us <= self.max_writer_us.saturating_mul(self.moves),
            "movement counters exceed their bounds",
        )
    }
}

/// One bounded observation of external placement, recorded by `tier.audit`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub parked_ms: u64,
    pub fast_ms: u64,
    pub sealed_through: u64,
    pub sealed_partitions: u64,
    pub first_through: u64,
    pub parked_head: u64,
    pub parked_moves: u64,
    pub parked_moved_transactions: u64,
    pub parked_frame_bytes: u64,
    pub parked_directory_bytes: u64,
    pub parked_file_bytes: u64,
    pub parked_locator_bytes: u64,
    pub parked_written_bytes: u64,
    pub parked_reused_bytes: u64,
    pub parked_object_reads: u64,
    pub parked_object_read_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
    pub resumed_head: u64,
    pub resumed_through: u64,
    pub resumed_moves: u64,
    pub resumed_moved_transactions: u64,
    pub resumed_frame_bytes: u64,
    pub resumed_directory_bytes: u64,
    pub resumed_file_bytes: u64,
    pub resumed_written_bytes: u64,
    pub resumed_reused_bytes: u64,
    pub resumed_locator_bytes: u64,
    pub restored_through: u64,
    pub restored_sealed_through: u64,
    pub paused_through: u64,
    pub paused_head: u64,
    pub external_files: u64,
    pub external_bytes: u64,
    pub tier_file_bytes: u64,
    pub base_file_bytes: u64,
    pub portable_file_bytes: u64,
    pub missing_rejections: u64,
    pub corrupt_rejections: u64,
    pub binding_rejections: u64,
    pub fallback_rejections: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let bad = || GoalError::Invalid("inconsistent external placement evidence".into());
    let Some(o) = observation else {
        return if passed { Err(bad()) } else { Ok(()) };
    };
    let parked_ranges = 1u64;
    if !passed
        || o.rows != ROWS
        || o.parked_ms != PARKED_MS
        || o.fast_ms != FAST_MS
        || o.sealed_through != SEALED
        || o.sealed_partitions != SEALED_RANGES
        || o.first_through != FIRST
        || o.parked_head != PARKED_HEAD
        || o.parked_moves != 1
        || o.parked_moved_transactions != FIRST
        || o.parked_frame_bytes == 0
        || o.parked_directory_bytes != 80 * parked_ranges + 4 * FIRST
        || Some(o.parked_file_bytes) != o.parked_frame_bytes.checked_add(o.parked_directory_bytes)
        || o.parked_locator_bytes != LOCATOR_BYTES
        || o.parked_written_bytes != o.parked_file_bytes
        || o.parked_reused_bytes != 0
        || o.parked_object_reads != 2
        || o.parked_file_bytes.checked_mul(2) != Some(o.parked_object_read_bytes)
        || o.writer_us != o.max_writer_us
        || o.resumed_head != RESUMED_HEAD
        || o.resumed_through != SEALED
        || o.resumed_moves != SEALED_RANGES - 1
        || o.resumed_moved_transactions != SEALED - FIRST
        || o.resumed_frame_bytes <= o.parked_frame_bytes
        || o.resumed_directory_bytes != 80 * SEALED_RANGES + 4 * SEALED
        || Some(o.resumed_file_bytes)
            != o.resumed_frame_bytes.checked_add(o.resumed_directory_bytes)
        || o.resumed_file_bytes.checked_sub(o.parked_file_bytes) != Some(o.resumed_written_bytes)
        || o.resumed_reused_bytes != 0
        || o.resumed_locator_bytes != LOCATOR_BYTES * SEALED_RANGES
        || o.restored_through != 0
        || o.restored_sealed_through != SEALED
        || o.paused_through != 0
        || o.paused_head != PARKED_HEAD
        || o.external_files != SEALED_RANGES
        || o.external_bytes != o.resumed_file_bytes
        || o.tier_file_bytes == 0
        || o.base_file_bytes == 0
        || o.portable_file_bytes == 0
        || o.missing_rejections != SEALED_RANGES
        || o.corrupt_rejections != 2
        || o.binding_rejections != 4
        || o.fallback_rejections != 3
    {
        return Err(bad());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    Observation {
        rows: ROWS,
        parked_ms: PARKED_MS,
        fast_ms: FAST_MS,
        sealed_through: SEALED,
        sealed_partitions: SEALED_RANGES,
        first_through: FIRST,
        parked_head: PARKED_HEAD,
        parked_moves: 1,
        parked_moved_transactions: FIRST,
        parked_frame_bytes: 1_200,
        parked_directory_bytes: 80 + 4 * FIRST,
        parked_file_bytes: 1_200 + 80 + 4 * FIRST,
        parked_locator_bytes: LOCATOR_BYTES,
        parked_written_bytes: 1_200 + 80 + 4 * FIRST,
        parked_reused_bytes: 0,
        parked_object_reads: 2,
        parked_object_read_bytes: 2584,
        prepare_us: 5,
        writer_us: 40,
        max_writer_us: 40,
        resumed_head: RESUMED_HEAD,
        resumed_through: SEALED,
        resumed_moves: 3,
        resumed_moved_transactions: 9,
        resumed_frame_bytes: 4_800,
        resumed_directory_bytes: 80 * SEALED_RANGES + 4 * SEALED,
        resumed_file_bytes: 4_800 + 80 * SEALED_RANGES + 4 * SEALED,
        resumed_written_bytes: 3876,
        resumed_reused_bytes: 0,
        resumed_locator_bytes: LOCATOR_BYTES * SEALED_RANGES,
        restored_through: 0,
        restored_sealed_through: SEALED,
        paused_through: 0,
        paused_head: PARKED_HEAD,
        external_files: SEALED_RANGES,
        external_bytes: 4_800 + 80 * SEALED_RANGES + 4 * SEALED,
        tier_file_bytes: 6_000,
        base_file_bytes: 7_200,
        portable_file_bytes: 7_000,
        missing_rejections: SEALED_RANGES,
        corrupt_rejections: 2,
        binding_rejections: 4,
        fallback_rejections: 3,
    }
}

#[cfg(test)]
mod tests;
