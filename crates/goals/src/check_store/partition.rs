//! Bounded observation of online frame-range sealing, independent of the engine.
use crate::bench_server::placement::directory;
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub(super) const ROWS: usize = 3;
pub(super) const HOT_ROWS: u64 = 6;
pub(super) const FAST_MS: u64 = 2;
pub(super) const SLOW_MS: u64 = 60_000;
pub(super) const HEAD: u64 = 18;
pub(super) const THROUGH: u64 = 12;
pub(super) const SEALED_BEFORE_KILL: u64 = 9;
pub(super) const RESUMED: u64 = 3;
pub(super) const DRAIN_TRANSACTIONS: u64 = 4;
pub(super) const DECODED_LIMIT: u64 = crate::bench_server::placement::MAX_DECODED;
pub(super) const STORED_LIMIT: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub rows: usize,
    pub hot_rows: u64,
    pub interval_ms: u64,
    pub head: u64,
    pub through: u64,
    pub partitions: u64,
    pub batches: u64,
    pub moved_transactions: u64,
    pub moved_bytes: u64,
    pub packed_frame_bytes: u64,
    pub decoded_bytes: u64,
    pub max_batch_transactions: u64,
    pub max_batch_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
    pub directory_bytes: u64,
    pub stored_frame_bytes: u64,
    pub baseline_stored_frame_bytes: u64,
    pub baseline_file_bytes: u64,
    pub partition_file_bytes: u64,
    pub sealed_before_kill: u64,
    pub packed_before_kill: u64,
    pub resumed_transactions: u64,
    pub restored_through: u64,
    pub restored_packed_frame_bytes: u64,
    pub drain_head: u64,
    pub drain_packed_frame_bytes: u64,
    pub drain_stored_frame_bytes: u64,
    pub oversized_head: u64,
    pub oversized_through: u64,
    pub oversized_batches: u64,
    pub oversized_max_batch_transactions: u64,
    pub oversized_stored_frame_bytes: u64,
    pub oversized_packed_frame_bytes: u64,
    pub caps_head: u64,
    pub caps_through: u64,
    pub caps_moved_transactions: u64,
    pub caps_batches: u64,
    pub caps_max_batch_transactions: u64,
    pub caps_max_batch_bytes: u64,
    pub caps_stored_frame_bytes: u64,
    pub caps_packed_frame_bytes: u64,
    pub caps_directory_bytes: u64,
}

pub(super) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let bad = || GoalError::Invalid("inconsistent online partition evidence".into());
    let Some(o) = observation else {
        return if passed { Err(bad()) } else { Ok(()) };
    };
    let rows = ROWS as u64;
    if !passed
        || o.rows != ROWS
        || o.hot_rows != HOT_ROWS
        || o.interval_ms != FAST_MS
        || o.head != HEAD
        || o.through != THROUGH
        || o.through + o.hot_rows != o.head
        || o.partitions != THROUGH / rows
        || o.batches != 1
        || o.batches > o.partitions
        || o.moved_transactions != o.through - SEALED_BEFORE_KILL
        || o.moved_bytes == 0
        || o.packed_before_kill == 0
        || o.packed_frame_bytes.checked_sub(o.packed_before_kill) != Some(o.moved_bytes)
        || o.decoded_bytes == 0
        || o.packed_frame_bytes == 0
        || o.packed_frame_bytes >= o.stored_frame_bytes
        || o.stored_frame_bytes == 0
        || o.stored_frame_bytes != o.baseline_stored_frame_bytes
        || directory(o.through, o.partitions) != Some(o.directory_bytes)
        || o.baseline_file_bytes < o.stored_frame_bytes
        || o.partition_file_bytes < o.stored_frame_bytes.saturating_add(o.directory_bytes)
        || o.max_batch_transactions == 0
        || o.max_batch_transactions > rows
        || o.max_batch_transactions.saturating_mul(o.batches) < o.moved_transactions
        || o.max_batch_bytes == 0
        || o.max_batch_bytes > DECODED_LIMIT
        || o.max_batch_bytes.saturating_mul(o.batches) < o.decoded_bytes
        || o.decoded_bytes < o.max_batch_bytes
        || o.max_writer_us > o.writer_us
        || o.max_writer_us.saturating_mul(o.batches) < o.writer_us
        || o.sealed_before_kill != SEALED_BEFORE_KILL
        || o.resumed_transactions != RESUMED
        || o.resumed_transactions > o.moved_transactions
        || o.restored_through != o.through
        || o.restored_packed_frame_bytes != o.packed_frame_bytes
        || o.drain_head != DRAIN_TRANSACTIONS
        || o.drain_stored_frame_bytes == 0
        || o.drain_packed_frame_bytes != o.drain_stored_frame_bytes
        || o.oversized_head != 3
        || o.oversized_through != o.oversized_head
        || o.oversized_batches != 2
        || o.oversized_max_batch_transactions != 2
        || o.oversized_stored_frame_bytes <= STORED_LIMIT
        || o.oversized_packed_frame_bytes != o.oversized_stored_frame_bytes
        || o.caps_head != 10
        || o.caps_through != o.caps_moved_transactions
        || o.caps_through != 9
        || o.caps_batches != 1
        || o.caps_max_batch_transactions != o.caps_through
        || o.caps_max_batch_bytes > DECODED_LIMIT
        || o.caps_max_batch_bytes <= 9 * 900 * 1024
        || o.caps_stored_frame_bytes > STORED_LIMIT
        || o.caps_packed_frame_bytes == 0
        || o.caps_packed_frame_bytes >= o.caps_stored_frame_bytes
        || directory(o.caps_through, o.caps_batches) != Some(o.caps_directory_bytes)
    {
        return Err(bad());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn fixture() -> Observation {
    Observation {
        rows: ROWS,
        hot_rows: HOT_ROWS,
        interval_ms: FAST_MS,
        head: HEAD,
        through: THROUGH,
        partitions: 4,
        batches: 1,
        moved_transactions: 3,
        moved_bytes: 1_200,
        packed_frame_bytes: 4_800,
        decoded_bytes: 9_600,
        max_batch_transactions: 3,
        max_batch_bytes: 9_600,
        prepare_us: 1,
        writer_us: 2,
        max_writer_us: 2,
        directory_bytes: 368,
        stored_frame_bytes: 14_400,
        baseline_stored_frame_bytes: 14_400,
        baseline_file_bytes: 32_768,
        partition_file_bytes: 33_792,
        sealed_before_kill: SEALED_BEFORE_KILL,
        packed_before_kill: 3_600,
        resumed_transactions: RESUMED,
        restored_through: THROUGH,
        restored_packed_frame_bytes: 4_800,
        drain_head: DRAIN_TRANSACTIONS,
        drain_packed_frame_bytes: 3_200,
        drain_stored_frame_bytes: 3_200,
        oversized_head: 3,
        oversized_through: 3,
        oversized_batches: 2,
        oversized_max_batch_transactions: 2,
        oversized_stored_frame_bytes: 262_144,
        oversized_packed_frame_bytes: 262_144,
        caps_head: 10,
        caps_through: 9,
        caps_moved_transactions: 9,
        caps_batches: 1,
        caps_max_batch_transactions: 9,
        caps_max_batch_bytes: 8_300_000,
        caps_stored_frame_bytes: 12_000,
        caps_packed_frame_bytes: 10_000,
        caps_directory_bytes: 116,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_shape_passes() {
        validate(true, Some(fixture())).expect("valid observation");
        assert!(matches!(validate(true, None), Err(GoalError::Invalid(_))));
        validate(false, None).expect("a failed run needs no evidence");
    }

    #[test]
    fn each_invariant_rejects_a_forgery() {
        let base = fixture();
        let mut cases: Vec<Observation> = Vec::new();
        let mut edit = |change: &dyn Fn(&mut Observation)| {
            let mut value = base;
            change(&mut value);
            cases.push(value);
        };
        edit(&|o| o.rows = 0);
        edit(&|o| o.hot_rows += 1);
        edit(&|o| o.interval_ms = SLOW_MS);
        edit(&|o| o.head += 1);
        edit(&|o| o.through -= 1);
        edit(&|o| o.partitions += 1);
        edit(&|o| o.batches = 0);
        edit(&|o| o.batches = 5);
        edit(&|o| o.moved_transactions -= 1);
        edit(&|o| o.moved_bytes = 0);
        edit(&|o| o.moved_bytes = u64::MAX);
        edit(&|o| o.packed_before_kill += 1);
        edit(&|o| o.decoded_bytes = 0);
        edit(&|o| o.packed_frame_bytes = 0);
        edit(&|o| o.packed_frame_bytes = o.stored_frame_bytes);
        edit(&|o| o.stored_frame_bytes += 1);
        edit(&|o| o.baseline_stored_frame_bytes += 1);
        edit(&|o| o.directory_bytes = 0);
        edit(&|o| o.baseline_file_bytes = 0);
        edit(&|o| o.partition_file_bytes = 0);
        edit(&|o| o.max_batch_transactions = 0);
        edit(&|o| o.max_batch_transactions = ROWS as u64 + 1);
        edit(&|o| o.max_batch_bytes = 0);
        edit(&|o| o.max_batch_bytes = DECODED_LIMIT + 1);
        edit(&|o| o.decoded_bytes = 1);
        edit(&|o| o.max_writer_us = o.writer_us + 1);
        edit(&|o| o.writer_us = o.max_writer_us * 8);
        edit(&|o| o.sealed_before_kill += 1);
        edit(&|o| o.resumed_transactions = 0);
        edit(&|o| o.resumed_transactions = 7);
        edit(&|o| o.restored_through -= 1);
        edit(&|o| o.restored_packed_frame_bytes += 1);
        edit(&|o| o.drain_head += 1);
        edit(&|o| o.drain_packed_frame_bytes -= 1);
        edit(&|o| o.drain_stored_frame_bytes = 0);
        edit(&|o| o.oversized_through -= 1);
        edit(&|o| o.oversized_batches = 1);
        edit(&|o| o.oversized_max_batch_transactions = 1);
        edit(&|o| o.oversized_stored_frame_bytes = STORED_LIMIT);
        edit(&|o| o.oversized_packed_frame_bytes -= 1);
        edit(&|o| o.caps_head = 9);
        edit(&|o| o.caps_through = 10);
        edit(&|o| o.caps_moved_transactions = 7);
        edit(&|o| o.caps_batches = 2);
        edit(&|o| o.caps_max_batch_transactions = 10);
        edit(&|o| o.caps_max_batch_transactions = 8);
        edit(&|o| o.caps_stored_frame_bytes = STORED_LIMIT + 1);
        edit(&|o| o.caps_max_batch_bytes = DECODED_LIMIT + 1);
        edit(&|o| o.caps_max_batch_bytes = DECODED_LIMIT / 2);
        edit(&|o| o.caps_packed_frame_bytes = 0);
        edit(&|o| o.caps_packed_frame_bytes = o.caps_stored_frame_bytes);
        edit(&|o| o.caps_directory_bytes = 0);
        for (index, case) in cases.iter().enumerate() {
            assert!(
                matches!(validate(true, Some(*case)), Err(GoalError::Invalid(_))),
                "forgery {index} was accepted"
            );
        }
        assert!(matches!(
            validate(false, Some(base)),
            Err(GoalError::Invalid(_))
        ));
    }
}
