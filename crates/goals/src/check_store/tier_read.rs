//! Verified frame-proof accounting over the external prefix. The proof index
//! covers one checked positional read per stored transaction; whole objects
//! remain the control and the fallback for uncovered positions.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub(super) use super::tier::{FAST_MS, FIRST, PARKED_MS, ROWS, SEALED, SEALED_RANGES};

use crate::bench_server::protocol::tier_read_mode;
pub(super) use crate::bench_server::protocol::{
    TIER_READ_AUTO as AUTO, TIER_READ_FRAME, TIER_READ_WHOLE,
};

pub(super) const RANGE_PROOF_BYTES: u64 = 40;
pub(super) const TRANSACTION_PROOF_BYTES: u64 = 36;
pub(super) const PUBLISHED_HEAD: u64 = 21;
pub(super) const PUBLISHED_RANGES: u64 = 7;
pub(super) const PAUSED_HEAD: u64 = SEALED + 3;
pub(super) const SEED_THROUGH: u64 = SEALED;
pub(super) const SEED_RANGES: u64 = SEALED_RANGES;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent verified frame reads: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// `40*ranges + 36*through` proof bytes, checked for overflow.
pub(crate) fn proof_bytes(ranges: u64, through: u64) -> Option<u64> {
    ranges
        .checked_mul(RANGE_PROOF_BYTES)?
        .checked_add(through.checked_mul(TRANSACTION_PROOF_BYTES)?)
}

/// The seven durable fields printed by `status ROOT --frame-index --tier-dir DIR`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Durable {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub through: u64,
    pub ranges: u64,
    pub proof_bytes: u64,
}

/// One flat `tier_reads` reply. All counters are since this bind.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub through: u64,
    pub ranges: u64,
    pub proof_bytes: u64,
    /// Always printed: `whole` on an unbound or local store.
    pub mode: String,
    pub pending: bool,
    pub built_ranges: u64,
    pub built_transactions: u64,
    pub backfill_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
    pub whole_reads: u64,
    pub whole_bytes: u64,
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

    pub(crate) fn durable(&self) -> Durable {
        Durable {
            store_id: self.store_id,
            head: self.head,
            external_through: self.external_through,
            external_ranges: self.external_ranges,
            through: self.through,
            ranges: self.ranges,
            proof_bytes: self.proof_bytes,
        }
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges
                && self.through <= self.external_through
                && self.ranges <= self.external_ranges
                && self.ranges <= self.through
                && self.through.div_ceil(256) <= self.ranges
                && (self.external_ranges == self.ranges) == (self.through == self.external_through)
                && Some(self.proof_bytes) == proof_bytes(self.ranges, self.through),
            "the verified prefix, ranges or proof size disagree",
        )?;
        ensure(
            tier_read_mode(&self.mode),
            "the read mode is neither whole, frame nor auto",
        )?;
        ensure(
            (self.external_through != 0 || self.whole_reads == 0)
                && (self.external_through != 0 || self.frame_reads == 0)
                && (self.mode == AUTO || self.through != 0 || self.frame_reads == 0),
            "read beyond covered tier history",
        )?;
        if self.mode == TIER_READ_WHOLE {
            ensure(
                !self.pending
                    && self.built_ranges == 0
                    && self.built_transactions == 0
                    && self.backfill_bytes == 0
                    && self.frame_reads == 0
                    && self.frame_bytes == 0,
                "whole reads extended coverage or counted frame work",
            )?;
        }
        if self.mode == AUTO {
            ensure(
                !self.pending
                    && self.built_ranges == 0
                    && self.built_transactions == 0
                    && self.backfill_bytes == 0
                    && self.prepare_us == 0
                    && self.writer_us == 0
                    && self.max_writer_us == 0,
                "auto reads built or extended durable proofs",
            )?;
        }
        ensure(
            !self.pending || (self.mode == TIER_READ_FRAME && self.through < self.external_through),
            "pending contradicts the verified prefix",
        )?;
        ensure(
            (self.frame_reads == 0) == (self.frame_bytes == 0)
                && self.frame_bytes >= self.frame_reads
                && (self.whole_reads == 0) == (self.whole_bytes == 0)
                && self.whole_bytes >= self.whole_reads,
            "read counters are malformed",
        )?;
        ensure(
            self.built_ranges <= self.ranges
                && self.built_transactions <= self.through
                && self.built_ranges <= self.built_transactions
                && self.built_transactions <= self.built_ranges.saturating_mul(256)
                && (self.built_ranges == 0) == (self.built_transactions == 0)
                && self.backfill_bytes <= self.whole_bytes,
            "built or backfilled proof work exceeds its bounds",
        )?;
        if self.backfill_bytes == 0 {
            ensure(
                self.prepare_us == 0 && self.writer_us == 0 && self.max_writer_us == 0,
                "timings exist without a backfill",
            )
        } else {
            ensure(
                self.built_ranges > 0
                    && self.max_writer_us <= self.writer_us
                    && self.writer_us <= self.max_writer_us.saturating_mul(self.built_ranges),
                "backfill timings are inconsistent",
            )
        }
    }
}

/// One bounded observation of verified frame reads, recorded by `tier.frame_damage`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub parked_ms: u64,
    pub fast_ms: u64,
    pub sealed_through: u64,
    pub sealed_ranges: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub control_through: u64,
    pub control_ranges: u64,
    pub control_built_transactions: u64,
    pub control_frame_reads: u64,
    pub control_whole: u64,
    pub control_read_bytes: u64,
    pub control_points: u64,
    pub control_matches: u64,
    pub unbound_points: u64,
    pub unbound_reads: u64,
    pub partial_through: u64,
    pub partial_ranges: u64,
    pub partial_built_ranges: u64,
    pub partial_built_transactions: u64,
    pub partial_pending: u64,
    pub partial_bytes: u64,
    pub resume_rewinds: u64,
    pub backfill_through: u64,
    pub backfill_ranges: u64,
    pub backfill_proof_bytes: u64,
    pub backfill_built_ranges: u64,
    pub backfill_built_transactions: u64,
    pub backfill_bytes: u64,
    pub backfill_frame_reads: u64,
    pub published_external_through: u64,
    pub published_external_ranges: u64,
    pub published_through: u64,
    pub published_ranges: u64,
    pub published_proof_bytes: u64,
    pub published_built_ranges: u64,
    pub published_built_transactions: u64,
    pub published_lag: u64,
    pub published_points: u64,
    pub published_matches: u64,
    pub outcome_frame_reads: u64,
    pub outcome_whole_reads: u64,
    pub outcome_matches: u64,
    pub paused_external_through: u64,
    pub paused_head: u64,
    pub paused_pending: u64,
    pub paused_indexed_through: u64,
    pub paused_covered_frame: u64,
    pub paused_covered_whole: u64,
    pub paused_uncovered_whole: u64,
    pub paused_uncovered_frame: u64,
    pub paused_files: u64,
    pub covered_points: u64,
    pub covered_frame_bytes: u64,
    pub covered_matches: u64,
    pub covered_whole_reads: u64,
    pub branch_matches: u64,
    pub branch_frame_reads: u64,
    pub branch_whole_reads: u64,
    pub retry_matches: u64,
    pub retry_frame_reads: u64,
    pub retry_whole_reads: u64,
    pub feed_reads: u64,
    pub feed_matches: u64,
    pub feed_frame_reads: u64,
    pub feed_whole: u64,
    pub accounting_checks: u64,
    pub accounting_matches: u64,
    pub damaged_files: u64,
    pub missing_open_rejections: u64,
    pub missing_point_ranges: u64,
    pub changed_open_rejections: u64,
    pub changed_point_ranges: u64,
    pub damaged_points: u64,
    pub isolated_points: u64,
    pub interior_ranges: u64,
    pub narrow_probes: u64,
    pub narrow_refused: u64,
    pub audit_rejections: u64,
    pub intact_points: u64,
    pub intact_matches: u64,
    pub portable_file_bytes: u64,
    pub restored_head: u64,
    pub restored_through: u64,
    pub restored_ranges: u64,
    pub restored_reads: u64,
    pub restored_points: u64,
    pub restored_matches: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let bad = || GoalError::Invalid("inconsistent verified frame-read evidence".into());
    let Some(o) = observation else {
        return if passed { Err(bad()) } else { Ok(()) };
    };
    let bytes = o
        .covered_frame_bytes
        .checked_add(80 * SEALED_RANGES + 4 * SEALED)
        .ok_or_else(bad)?;
    if !passed
        || o.rows != ROWS
        || o.parked_ms != PARKED_MS
        || o.fast_ms != FAST_MS
        || o.sealed_through != SEALED
        || o.sealed_ranges != SEALED_RANGES
        || o.external_through != SEED_THROUGH
        || o.external_ranges != SEED_RANGES
        || o.control_through != 0
        || o.control_ranges != 0
        || o.control_built_transactions != 0
        || o.control_frame_reads != 0
        || o.control_whole != 1
        || bytes.checked_mul(ROWS as u64) != Some(o.control_read_bytes)
        || o.control_points != SEALED
        || o.control_matches != SEALED
        || o.unbound_points != SEALED
        || o.unbound_reads != 0
        || o.partial_through != FIRST
        || o.partial_ranges != 1
        || o.partial_built_ranges != 1
        || o.partial_built_transactions != FIRST
        || o.partial_pending != 1
        || o.partial_bytes == 0
        || o.backfill_bytes.checked_add(o.partial_bytes) != Some(bytes)
        || o.resume_rewinds != 0
        || o.backfill_through != SEALED
        || o.backfill_ranges != SEALED_RANGES
        || o.backfill_proof_bytes != proof_bytes(SEALED_RANGES, SEALED).unwrap_or(u64::MAX)
        || o.backfill_built_ranges != SEALED_RANGES - 1
        || o.backfill_built_transactions != SEALED - FIRST
        || o.backfill_bytes == 0
        || o.backfill_frame_reads != 0
        || o.published_external_through != PUBLISHED_HEAD
        || o.published_external_ranges != PUBLISHED_RANGES
        || o.published_through != PUBLISHED_HEAD
        || o.published_ranges != PUBLISHED_RANGES
        || o.published_proof_bytes
            != proof_bytes(PUBLISHED_RANGES, PUBLISHED_HEAD).unwrap_or(u64::MAX)
        || o.published_built_ranges != PUBLISHED_RANGES
        || o.published_built_transactions != PUBLISHED_HEAD
        || o.published_lag != 0
        || o.published_points != 3
        || o.published_matches != o.published_points
        || o.outcome_frame_reads != 1
        || o.outcome_whole_reads != 0
        || o.outcome_matches != 1
        || o.paused_external_through != SEED_THROUGH
        || o.paused_head != PAUSED_HEAD
        || o.paused_pending != 0
        || o.paused_indexed_through != SEALED
        || o.paused_covered_frame != 1
        || o.paused_covered_whole != 0
        || o.paused_uncovered_whole != 1
        || o.paused_uncovered_frame != 0
        || o.paused_files != SEALED_RANGES
        || o.covered_points != SEALED
        || o.covered_frame_bytes < SEALED
        || o.covered_matches != SEALED
        || o.covered_whole_reads != 0
        || o.branch_matches != 1
        || o.branch_frame_reads != 1
        || o.branch_whole_reads != 0
        || o.retry_matches != 1
        || o.retry_frame_reads != 1
        || o.retry_whole_reads != 0
        || o.feed_reads != 4
        || o.feed_matches != 4
        || o.feed_frame_reads != 0
        || o.feed_whole != 1
        || o.accounting_checks != 3
        || o.accounting_matches != o.accounting_checks
        || o.damaged_files != SEALED_RANGES
        || o.missing_open_rejections != 2
        || o.changed_open_rejections != 2
        || o.interior_ranges != SEALED_RANGES - 2
        || o.missing_point_ranges != o.interior_ranges
        || o.changed_point_ranges != o.interior_ranges
        || o.damaged_points != 2 * FIRST * o.interior_ranges
        || o.isolated_points != 2 * (SEALED - FIRST) * o.interior_ranges
        || o.narrow_probes != SEALED * o.interior_ranges
        || o.narrow_refused != o.interior_ranges
        || o.audit_rejections != 3 * SEALED_RANGES
        || o.intact_points != SEALED
        || o.intact_matches != SEALED
        || o.portable_file_bytes == 0
        || o.restored_head != SEALED
        || o.restored_through != 0
        || o.restored_ranges != 0
        || o.restored_reads != 0
        || o.restored_points != SEALED
        || o.restored_matches != SEALED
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
        sealed_ranges: SEALED_RANGES,
        external_through: SEED_THROUGH,
        external_ranges: SEED_RANGES,
        control_through: 0,
        control_ranges: 0,
        control_built_transactions: 0,
        control_frame_reads: 0,
        control_whole: 1,
        control_read_bytes: 3 * 10240,
        control_points: SEALED,
        control_matches: SEALED,
        unbound_points: SEALED,
        unbound_reads: 0,
        partial_through: FIRST,
        partial_ranges: 1,
        partial_built_ranges: 1,
        partial_built_transactions: FIRST,
        partial_pending: 1,
        partial_bytes: 2048,
        resume_rewinds: 0,
        backfill_through: SEALED,
        backfill_ranges: SEALED_RANGES,
        backfill_proof_bytes: 592,
        backfill_built_ranges: SEALED_RANGES - 1,
        backfill_built_transactions: SEALED - FIRST,
        backfill_bytes: 8_192,
        backfill_frame_reads: 0,
        published_external_through: PUBLISHED_HEAD,
        published_external_ranges: PUBLISHED_RANGES,
        published_through: PUBLISHED_HEAD,
        published_ranges: PUBLISHED_RANGES,
        published_proof_bytes: 1_036,
        published_built_ranges: PUBLISHED_RANGES,
        published_built_transactions: PUBLISHED_HEAD,
        published_lag: 0,
        published_points: 3,
        published_matches: 3,
        outcome_frame_reads: 1,
        outcome_whole_reads: 0,
        outcome_matches: 1,
        paused_external_through: SEED_THROUGH,
        paused_head: PAUSED_HEAD,
        paused_pending: 0,
        paused_indexed_through: SEALED,
        paused_covered_frame: 1,
        paused_covered_whole: 0,
        paused_uncovered_whole: 1,
        paused_uncovered_frame: 0,
        paused_files: SEALED_RANGES,
        covered_points: SEALED,
        covered_frame_bytes: 9872,
        covered_matches: SEALED,
        covered_whole_reads: 0,
        branch_matches: 1,
        branch_frame_reads: 1,
        branch_whole_reads: 0,
        retry_matches: 1,
        retry_frame_reads: 1,
        retry_whole_reads: 0,
        feed_reads: 4,
        feed_matches: 4,
        feed_frame_reads: 0,
        feed_whole: 1,
        accounting_checks: 3,
        accounting_matches: 3,
        damaged_files: SEALED_RANGES,
        missing_open_rejections: 2,
        missing_point_ranges: 2,
        changed_open_rejections: 2,
        changed_point_ranges: 2,
        damaged_points: 4 * FIRST,
        isolated_points: 4 * (SEALED - FIRST),
        interior_ranges: 2,
        narrow_probes: SEALED * 2,
        narrow_refused: 2,
        audit_rejections: 3 * SEALED_RANGES,
        intact_points: SEALED,
        intact_matches: SEALED,
        portable_file_bytes: 4_096,
        restored_head: SEALED,
        restored_through: 0,
        restored_ranges: 0,
        restored_reads: 0,
        restored_points: SEALED,
        restored_matches: SEALED,
    }
}

#[cfg(test)]
mod tests;
