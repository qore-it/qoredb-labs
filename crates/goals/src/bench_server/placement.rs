//! Wire accounting shared by the live comparison and the restart checks.
use super::{
    matched::{Result, ensure},
    protocol::Partition,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const MAX_DECODED: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub through: u64,
    pub partitions: u64,
    pub hot_rows: u64,
    pub stored_frame_bytes: u64,
    pub packed_frame_bytes: u64,
    pub directory_bytes: u64,
    pub options: Option<Partition>,
    pub pending: bool,
    pub batches: u64,
    pub moved_transactions: u64,
    pub moved_bytes: u64,
    pub decoded_bytes: u64,
    pub max_batch_transactions: u64,
    pub max_batch_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

pub(crate) fn directory(through: u64, partitions: u64) -> Option<u64> {
    partitions
        .checked_mul(80)?
        .checked_add(through.checked_mul(4)?)
}

impl Status {
    pub fn parse(value: Value) -> Result<Self> {
        ensure(value.get("options").is_some(), "missing movement policy")?;
        let state: Self = serde_json::from_value(value)?;
        state.check()?;
        Ok(state)
    }

    pub fn same_layout(&self, other: &Self) -> bool {
        self.store_id == other.store_id
            && self.head == other.head
            && self.through == other.through
            && self.partitions == other.partitions
            && self.stored_frame_bytes == other.stored_frame_bytes
            && self.packed_frame_bytes == other.packed_frame_bytes
            && self.directory_bytes == other.directory_bytes
    }

    pub fn check(&self) -> Result<()> {
        ensure(
            self.through <= self.head
                && self.hot_rows == self.head - self.through
                && self.partitions <= self.through
                && self.through.div_ceil(256) <= self.partitions
                && self.stored_frame_bytes >= self.head
                && (self.stored_frame_bytes == 0) == (self.head == 0)
                && self.packed_frame_bytes >= self.through
                && self.packed_frame_bytes <= self.stored_frame_bytes
                && (self.packed_frame_bytes == 0) == (self.through == 0)
                && (self.packed_frame_bytes == self.stored_frame_bytes)
                    == (self.through == self.head)
                && directory(self.through, self.partitions) == Some(self.directory_bytes),
            "inconsistent sealed range accounting",
        )?;
        ensure(
            self.pending
                == self
                    .options
                    .as_ref()
                    .is_some_and(|o| self.hot_rows.saturating_sub(o.hot_rows) >= o.rows as u64),
            "pending flag contradicts the hot window",
        )?;
        if self.batches == 0 {
            return ensure(
                [
                    self.moved_transactions,
                    self.moved_bytes,
                    self.decoded_bytes,
                    self.max_batch_transactions,
                    self.max_batch_bytes,
                    self.prepare_us,
                    self.writer_us,
                    self.max_writer_us,
                ]
                .iter()
                .all(|v| *v == 0),
                "phantom movement work",
            );
        }
        let width = self.options.as_ref().map_or(0, |o| o.rows as u64);
        ensure(
            self.batches <= self.partitions
                && self.moved_transactions <= self.through
                && self.moved_transactions >= self.batches
                && self.moved_bytes >= self.moved_transactions
                && self.moved_bytes <= self.packed_frame_bytes
                && (self.moved_transactions == self.through) == (self.batches == self.partitions)
                && (self.moved_bytes == self.packed_frame_bytes)
                    == (self.batches == self.partitions)
                && (1..=width).contains(&self.max_batch_transactions)
                && (1..=MAX_DECODED).contains(&self.max_batch_bytes)
                && self.max_batch_transactions <= self.moved_transactions
                && self.moved_transactions
                    <= self.max_batch_transactions.saturating_mul(self.batches)
                && self.max_batch_bytes <= self.decoded_bytes
                && self.decoded_bytes <= self.max_batch_bytes.saturating_mul(self.batches)
                && self.max_writer_us <= self.writer_us
                && self.writer_us <= self.max_writer_us.saturating_mul(self.batches),
            "movement exceeded work bounds",
        )
    }
}
