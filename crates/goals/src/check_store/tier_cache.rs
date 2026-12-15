//! Demand-driven transient proof cache over unproved external sparse reads.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use super::tier::{ROWS, SEALED, SEALED_RANGES};
use super::tier_read::proof_bytes;
use crate::bench_server::protocol::{
    MAX_TIER_CACHE_BYTES, MIN_TIER_CACHE_BYTES, TIER_READ_AUTO, tier_read_mode,
};

/// Entry cost is the locator plus one 36-byte record per stored position.
pub(crate) const ENTRY_BASE_BYTES: u64 = 116;
pub(crate) const ENTRY_POSITION_BYTES: u64 = 36;
pub(crate) const ENTRY_LIMIT: u64 = 8_192;
/// Singletons never enter either segment.
pub(crate) const MIN_ENTRY_BYTES: u64 = ENTRY_BASE_BYTES + 2 * ENTRY_POSITION_BYTES;
pub(crate) const MAX_ENTRY_BYTES: u64 = ENTRY_BASE_BYTES + ENTRY_POSITION_BYTES * 256;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent transient proof cache: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// Bytes retained for a range of `width` stored positions.
pub(crate) fn entry_bytes(width: u64) -> Option<u64> {
    ENTRY_BASE_BYTES.checked_add(width.checked_mul(ENTRY_POSITION_BYTES)?)
}

/// Three quarters of the budget, rounded down, without overflow on forged input.
pub(crate) fn protected_limit(budget: u64) -> u64 {
    budget / 4 * 3 + (budget % 4) * 3 / 4
}

/// One flat `tier_cache` reply. All counters are since this bind.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub mode: String,
    pub budget_bytes: u64,
    pub protected_limit: u64,
    pub entry_limit: u64,
    pub resident_ranges: u64,
    pub resident_bytes: u64,
    pub protected_ranges: u64,
    pub protected_bytes: u64,
    pub hits: u64,
    pub misses: u64,
    pub admissions: u64,
    pub evictions: u64,
    pub promotions: u64,
    pub demotions: u64,
    pub oversized: u64,
    pub singletons: u64,
    pub races: u64,
    pub saved_bytes: u64,
    pub build_us: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("reply is not an object"))?
            .len();
        if fields != 20 {
            return Err(invalid("reply does not carry the 20 documented fields"));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(tier_read_mode(&self.mode), "the mode is not a read mode")?;
        if self.mode != TIER_READ_AUTO {
            ensure(
                self.budget_bytes == 0
                    && self.protected_limit == 0
                    && self.entry_limit == 0
                    && self.resident_ranges == 0
                    && self.resident_bytes == 0
                    && self.protected_ranges == 0
                    && self.protected_bytes == 0
                    && self.hits == 0
                    && self.misses == 0
                    && self.admissions == 0
                    && self.evictions == 0
                    && self.promotions == 0
                    && self.demotions == 0
                    && self.oversized == 0
                    && self.singletons == 0
                    && self.races == 0
                    && self.saved_bytes == 0
                    && self.build_us == 0,
                "a non-auto mode reported cache state",
            )?;
            return Ok(());
        }
        ensure(
            (MIN_TIER_CACHE_BYTES as u64..=MAX_TIER_CACHE_BYTES as u64)
                .contains(&self.budget_bytes)
                && self.protected_limit == protected_limit(self.budget_bytes)
                && self.entry_limit == ENTRY_LIMIT,
            "the budget, protected limit or entry limit is wrong",
        )?;
        let segment = |n: u64, bytes: u64| {
            (n * MIN_ENTRY_BYTES..=n * MAX_ENTRY_BYTES).contains(&bytes)
                && (bytes - n * ENTRY_BASE_BYTES).is_multiple_of(ENTRY_POSITION_BYTES)
        };
        ensure(
            self.resident_ranges <= self.entry_limit
                && self.resident_bytes <= self.budget_bytes
                && self.protected_ranges <= self.resident_ranges
                && self.protected_bytes <= self.protected_limit
                && self.protected_bytes <= self.resident_bytes
                && segment(self.protected_ranges, self.protected_bytes)
                && segment(
                    self.resident_ranges - self.protected_ranges,
                    self.resident_bytes - self.protected_bytes,
                ),
            "resident or protected ranges and bytes are malformed",
        )?;
        let classified = self
            .admissions
            .checked_add(self.oversized)
            .and_then(|n| n.checked_add(self.singletons))
            .and_then(|n| n.checked_add(self.races));
        ensure(
            classified == Some(self.misses),
            "misses are not admissions, bypasses and duplicate fills",
        )?;
        ensure(
            self.evictions <= self.admissions
                && self.resident_ranges == self.admissions - self.evictions
                && self.promotions <= self.hits
                && self.demotions <= self.promotions
                && self.protected_ranges == self.promotions - self.demotions
                && (self.admissions == 0) == (self.resident_ranges == 0)
                && (self.admissions > 0
                    || (self.build_us == 0 && self.races == 0 && self.hits == 0))
                && (self.budget_bytes < MAX_ENTRY_BYTES || self.oversized == 0)
                && (self.hits == 0) == (self.saved_bytes == 0),
            "admission, eviction or promotion counters disagree",
        )
    }
}

/// One bounded observation of the transient cache, recorded by `tier.cache_damage`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: u64,
    pub budget_bytes: u64,
    pub protected_limit: u64,
    pub entry_limit: u64,
    pub cold_misses: u64,
    pub cold_admissions: u64,
    pub cold_whole_bytes: u64,
    pub hits: u64,
    pub hit_frame_bytes: u64,
    pub saved_bytes: u64,
    pub evictions: u64,
    pub promotions: u64,
    pub demotions: u64,
    pub resident_ranges: u64,
    pub resident_bytes: u64,
    pub protected_ranges: u64,
    pub protected_bytes: u64,
    pub oversized: u64,
    pub singletons: u64,
    pub races: u64,
    pub isolation_reads: u64,
    pub isolation_events: u64,
    pub restart_misses: u64,
    pub restart_hits: u64,
    pub durable_unchanged: u64,
    pub durable_proof_bytes: u64,
    pub durable_hits: u64,
    pub durable_misses: u64,
    pub damaged_refusals: u64,
    pub fenced: u64,
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    frames: Option<super::tier_read::Observation>,
    cache: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("tier.cache_damage"), cache)?;
    if let Some(o) = cache {
        ensure(
            super::runner::service::TIER_CACHE_CHECKS
                .iter()
                .all(|id| passed(id))
                && frames.is_some_and(|f| {
                    f.partial_bytes == o.cold_whole_bytes
                        && f.backfill_proof_bytes == o.durable_proof_bytes
                }),
            "cache evidence disagrees with its checks or the frame inventory",
        )?;
    }
    Ok(())
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let bad = || GoalError::Invalid("inconsistent transient proof cache evidence".into());
    let Some(o) = observation else {
        return if passed { Err(bad()) } else { Ok(()) };
    };
    let total = o.cold_whole_bytes.checked_mul(2).ok_or_else(bad)?;
    if !passed
        || o.rows != ROWS as u64
        || o.budget_bytes != 300
        || o.protected_limit != 225
        || o.entry_limit != ENTRY_LIMIT
        || o.cold_misses != 1
        || o.cold_admissions != 1
        || o.hits != 2
        || o.hit_frame_bytes < 2 * 42
        || o.hit_frame_bytes.saturating_add(42 + 80 + 4 * ROWS as u64) > o.cold_whole_bytes
        || o.hit_frame_bytes.checked_add(o.saved_bytes) != Some(total)
        || o.evictions != 2
        || o.promotions != 1
        || o.demotions != 1
        || o.resident_ranges != 1
        || o.resident_bytes != entry_bytes(3).unwrap_or(u64::MAX)
        || o.protected_ranges != 0
        || o.protected_bytes != 0
        || o.oversized != 2
        || o.singletons != 2
        || o.races != 0
        || o.isolation_reads != 4
        || o.isolation_events != 0
        || o.restart_misses != 1
        || o.restart_hits != 0
        || o.durable_unchanged != 1
        || o.durable_proof_bytes != proof_bytes(SEALED_RANGES, SEALED).unwrap_or(u64::MAX)
        || o.durable_hits != 0
        || o.durable_misses != 0
        || o.damaged_refusals != 1
        || o.fenced != 1
    {
        return Err(bad());
    }
    Ok(())
}

/// The measured fixture for `tier_cache` evidence.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    Observation {
        rows: ROWS as u64,
        budget_bytes: 300,
        protected_limit: 225,
        entry_limit: ENTRY_LIMIT,
        cold_misses: 1,
        cold_admissions: 1,
        cold_whole_bytes: 2_048,
        hits: 2,
        hit_frame_bytes: 256,
        saved_bytes: 3_840,
        evictions: 2,
        promotions: 1,
        demotions: 1,
        resident_ranges: 1,
        resident_bytes: 224,
        protected_ranges: 0,
        protected_bytes: 0,
        oversized: 2,
        singletons: 2,
        races: 0,
        isolation_reads: 4,
        isolation_events: 0,
        restart_misses: 1,
        restart_hits: 0,
        durable_unchanged: 1,
        durable_proof_bytes: 592,
        durable_hits: 0,
        durable_misses: 0,
        damaged_refusals: 1,
        fenced: 1,
    }
}

#[cfg(test)]
mod tests;
