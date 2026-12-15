//! Bound the observations from one admission, interrupted backfill and eager control.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub(super) const SEED: u64 = 20;
pub(super) const ROWS: u64 = 2;
pub(super) const BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    pub transactions: u64,
    pub batches: u64,
    pub decoded_bytes: u64,
    pub max_batch_bytes: u64,
    pub max_batch_transactions: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

impl Work {
    pub fn valid(&self, expected: u64) -> bool {
        self.transactions == expected
            && (expected.div_ceil(ROWS)..=expected).contains(&self.batches)
            && (1..=ROWS).contains(&self.max_batch_transactions)
            && self.max_batch_transactions * self.batches >= expected
            && (1..=BYTES).contains(&self.max_batch_bytes)
            && (self.max_batch_bytes..=self.max_batch_bytes * self.batches)
                .contains(&self.decoded_bytes)
            && self.max_writer_us <= self.writer_us
            && self.max_writer_us.saturating_mul(self.batches) >= self.writer_us
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub built_through: u64,
    pub trigger_scans: u64,
    pub selective_scan_bytes: u64,
    pub before_kill: Work,
    pub resumed: Work,
    pub eager: Work,
    pub scan_bytes: u64,
    pub index_bytes: u64,
    pub caught_up_postings: u64,
    pub loaded_file_bytes: u64,
    pub auto_file_bytes: u64,
    pub eager_file_bytes: u64,
}

pub(super) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let bad = || GoalError::Invalid("inconsistent online maintenance evidence".into());
    let Some(o) = observation else {
        return if passed { Err(bad()) } else { Ok(()) };
    };
    if !passed
        || !(SEED + 4..=SEED + super::plan::MAX_COMMITS as u64 + 1).contains(&o.built_through)
        || o.trigger_scans != 3
        || !(1..=3 * 64 * 1024 * 1024).contains(&o.selective_scan_bytes)
        || !o.before_kill.valid(ROWS)
        || o.before_kill.batches != 1
        || !o.resumed.valid(o.built_through - ROWS)
        || !o.eager.valid(o.built_through)
        || o.before_kill.decoded_bytes + o.resumed.decoded_bytes != o.eager.decoded_bytes
        || !(1..=64 * 1024 * 1024).contains(&o.scan_bytes)
        || !(1..o.scan_bytes).contains(&o.index_bytes)
        || o.caught_up_postings == 0
        || [o.loaded_file_bytes, o.auto_file_bytes, o.eager_file_bytes].contains(&0)
    {
        return Err(bad());
    }
    Ok(())
}
