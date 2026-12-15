//! Missing event times are legal. Track the expected index size separately
//! from the number of recorded versions so a missing entry is not a negative.

use crate::error::StorageResult;
use crate::frame::{self, RuleCompression};
use crate::schema::{HISTORY, METADATA, TIME, TIMED_KEY};
use crate::{Error, Result, StoreId, StoreInfo, Transaction};
use redb::{ReadTransaction, ReadableTable, ReadableTableMetadata, WriteTransaction};
use serde::{Deserialize, Serialize};

mod backfill;
pub(crate) use backfill::TimeBatch;
pub use backfill::TimeProgress;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Coverage {
    id: StoreId,
    through: u64,
    timed: u64,
}

impl Coverage {
    fn new(id: StoreId) -> Self {
        Self {
            id,
            through: 0,
            timed: 0,
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        frame::pack(&frame::canonical(self)?, &RuleCompression)
    }

    fn include(&mut self, group: &Transaction) -> Result<()> {
        if group.sequence.checked_sub(1) != Some(self.through) || group.store_id != self.id {
            return Err(Error::Corrupt("nonconsecutive event-time coverage"));
        }
        let n = group
            .events
            .iter()
            .filter(|event| event.event_time.is_some())
            .count() as u64;
        self.timed = self
            .timed
            .checked_add(n)
            .ok_or(Error::Limit("event-time count exhausted"))?;
        self.through = group.sequence;
        Ok(())
    }

    fn check(&self, head: u64, entries: u64) -> Result<()> {
        if self.timed > entries || (self.through == head && self.timed != entries) {
            return Err(Error::Corrupt("incomplete event-time index"));
        }
        Ok(())
    }
}

pub(crate) fn initialize(tx: &WriteTransaction, id: StoreId) -> Result<()> {
    let marker = Coverage::new(id);
    tx.open_table(METADATA)
        .storage()?
        .insert(TIMED_KEY, marker.encode()?.as_slice())
        .storage()?;
    Ok(())
}

fn load(
    table: &impl ReadableTable<u8, &'static [u8]>,
    id: StoreId,
    head: u64,
) -> Result<Option<Coverage>> {
    let Some(row) = table.get(TIMED_KEY).storage()? else {
        return Ok(None);
    };
    let marker: Coverage = serde_json::from_slice(&frame::unpack(row.value())?)
        .map_err(|_| Error::Corrupt("invalid event-time coverage"))?;
    if marker.id != id || marker.through > head {
        return Err(Error::Corrupt(
            "event-time coverage has wrong identity or head",
        ));
    }
    Ok(Some(marker))
}

pub(crate) fn advance(tx: &WriteTransaction, group: &Transaction) -> Result<()> {
    let mut meta = tx.open_table(METADATA).storage()?;
    let Some(mut marker) = load(&meta, group.store_id, group.sequence - 1)? else {
        return Ok(());
    };
    // A legacy writer or an interrupted verification can leave a gap.
    if marker.through < group.sequence - 1 {
        return Ok(());
    }
    marker.include(group)?;
    marker.check(
        group.sequence,
        tx.open_table(TIME).storage()?.len().storage()?,
    )?;
    meta.insert(TIMED_KEY, marker.encode()?.as_slice())
        .storage()?;
    Ok(())
}

pub(crate) fn check_history(tx: &ReadTransaction, info: StoreInfo) -> Result<()> {
    if tx.open_table(HISTORY).storage()?.len().storage()? != info.events {
        return Err(Error::Corrupt("incomplete recorded history"));
    }
    Ok(())
}

fn coverage(tx: &ReadTransaction, info: StoreInfo) -> Result<(Option<Coverage>, u64)> {
    check_history(tx, info)?;
    let n = tx.open_table(TIME).storage()?.len().storage()?;
    if n > info.events {
        return Err(Error::Corrupt("too many event-time entries"));
    }
    let marker = load(
        &tx.open_table(METADATA).storage()?,
        info.store_id,
        info.head,
    )?;
    if let Some(marker) = &marker {
        marker.check(info.head, n)?;
    }
    Ok((marker, n))
}

pub(crate) fn indexed(tx: &ReadTransaction, info: StoreInfo) -> Result<bool> {
    let (marker, n) = coverage(tx, info)?;
    // With no omitted times, cardinality is already known from the authority.
    Ok(n == info.events || marker.is_some_and(|m| m.through == info.head))
}
