//! Parallel command stores. Only the ordered ledger can seal their prefix.

use super::codec::Stored;
use super::{Command, Failure, Head, Result};
use crate::handoff::owner::digest;
use crate::{CommitRequest, Mutation, Operation, RecoveryMode, Selector, Store, StoreId};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

const LANES: usize = 2;
const DATA: &str = "data";
const NAMES: [&str; LANES] = ["x", "y"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seal {
    /// Highest slot sealed on both lanes and in the ordered ledger.
    pub(super) through: u64,
    head: Option<Head>,
    lanes: [Lane; LANES],
}

/// One lane's volume binding and the durable endpoints the seal claims for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lane {
    id: StoreId,
    height: u64,
    endpoint: u64,
}

/// One immutable command row. The slot and lane are bound inside the payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    slot: u64,
    lane: u8,
    prior: Head,
    command: Command,
}

impl Seal {
    fn check(&self) -> Result<()> {
        if self.lanes[0].id == self.lanes[1].id {
            return Err(Failure::Corrupt);
        }
        match (&self.head, self.through) {
            (None, 0) => {}
            (Some(head), 1..) if head.slot == self.through => {}
            _ => return Err(Failure::Corrupt),
        }
        for (index, lane) in self.lanes.iter().enumerate() {
            let endpoint = endpoint(self.through, index);
            if lane.endpoint != endpoint || (lane.height == 0) != (endpoint == 0) {
                return Err(Failure::Corrupt);
            }
        }
        Ok(())
    }
}

pub(super) struct Bands {
    ids: [StoreId; LANES],
    lanes: [Store; LANES],
}

impl Bands {
    /// Creates both lane stores and returns the empty seal.
    pub(super) fn create(root: &Path) -> Result<Seal> {
        let data = prepare(root)?;
        let x = Store::create_with_recovery(
            data.join(NAMES[0]),
            super::storage::OPTIONS,
            RecoveryMode::AllocatorSnapshot,
        )?;
        let y = Store::create_with_recovery(
            data.join(NAMES[1]),
            super::storage::OPTIONS,
            RecoveryMode::AllocatorSnapshot,
        )?;
        let ids = [x.info()?.store_id, y.info()?.store_id];
        let lane = Lane {
            id: ids[0],
            height: 0,
            endpoint: 0,
        };
        let seal = Seal {
            through: 0,
            head: None,
            lanes: [lane, Lane { id: ids[1], ..lane }],
        };
        seal.check()?;
        Ok(seal)
    }

    /// Reopens both lanes and verifies the seal's volumes and endpoints.
    pub(super) fn open(root: &Path, seal: &Seal) -> Result<Self> {
        seal.check()?;
        let data = root.join(DATA);
        let x = Store::open_without_full_repair(data.join(NAMES[0]), super::storage::OPTIONS)?;
        let y = Store::open_without_full_repair(data.join(NAMES[1]), super::storage::OPTIONS)?;
        let ids = [x.info()?.store_id, y.info()?.store_id];
        let bands = Self { ids, lanes: [x, y] };
        bands.adopt(seal)?;
        Ok(bands)
    }

    /// Commit each affected lane once, then verify both before sealing.
    pub(super) fn stage(&mut self, seal: &Seal, entries: &[(Head, Stored)]) -> Result<Seal> {
        self.bind(seal)?;
        if entries.is_empty() {
            return Err(Failure::Invalid);
        }
        if entries.len() > super::live::MAX_RUN {
            return Err(Failure::Limit);
        }
        let rows = plan(seal, entries)?;
        let mut writes: [Vec<Row>; LANES] = [Vec::new(), Vec::new()];
        for (lane, planned) in rows.iter().enumerate() {
            for row in planned {
                match self.find(lane, row.slot, None)? {
                    Some(old) if old == *row => {}
                    Some(_) => return Err(Failure::Invalid),
                    None => writes[lane].push(row.clone()),
                }
            }
        }
        self.persist(writes)?;
        let next = self.advance(seal, entries)?;
        self.confirm(&next, entries)?;
        Ok(next)
    }

    /// Loads exactly one sealed command, bound to the requested slot and digest.
    pub(super) fn read(&self, seal: &Seal, head: &Head) -> Result<Stored> {
        self.bind(seal)?;
        if head.slot == 0 {
            return Err(Failure::Invalid);
        }
        if head.slot > seal.through {
            return Err(Failure::Stale);
        }
        if head.slot == seal.through && seal.head.as_ref() != Some(head) {
            return Err(Failure::Corrupt);
        }
        let lane = lane_of(head.slot);
        let row = self
            .find(lane, head.slot, Some(seal.lanes[lane].height))?
            .ok_or(Failure::Corrupt)?;
        if row.slot != head.slot || usize::from(row.lane) != lane {
            return Err(Failure::Corrupt);
        }
        if row.prior.advance(&row.command)? != *head {
            return Err(Failure::Corrupt);
        }
        Ok(Stored::Complete {
            prior: row.prior,
            command: row.command,
        })
    }

    pub(super) fn frames(&self) -> Result<u64> {
        let mut bytes = 0u64;
        for lane in &self.lanes {
            bytes = bytes
                .checked_add(lane.info()?.stored_frame_bytes)
                .ok_or(Failure::Limit)?;
        }
        Ok(bytes)
    }

    fn adopt(&self, seal: &Seal) -> Result<()> {
        self.bind(seal)?;
        for (index, bound) in seal.lanes.iter().enumerate() {
            let info = self.lanes[index].info()?;
            if info.store_id != bound.id || info.head < bound.height {
                return Err(Failure::Corrupt);
            }
        }
        if let Some(head) = &seal.head {
            let Stored::Complete { prior, .. } = self.read(seal, head)? else {
                return Err(Failure::Corrupt);
            };
            if prior.slot > 0 {
                self.read(seal, &prior)?;
            }
        }
        Ok(())
    }

    fn bind(&self, seal: &Seal) -> Result<()> {
        seal.check()?;
        for (index, lane) in seal.lanes.iter().enumerate() {
            if lane.id != self.ids[index] {
                return Err(Failure::Corrupt);
            }
        }
        Ok(())
    }

    fn advance(&self, seal: &Seal, entries: &[(Head, Stored)]) -> Result<Seal> {
        let last = entries.last().ok_or(Failure::Invalid)?.0.clone();
        if last.slot.checked_sub(seal.through) != Some(entries.len() as u64) {
            return Err(Failure::Corrupt);
        }
        let mut lanes = seal.lanes;
        for (index, lane) in lanes.iter_mut().enumerate() {
            let info = self.lanes[index].info()?;
            if info.store_id != self.ids[index] {
                return Err(Failure::Corrupt);
            }
            let endpoint = endpoint(last.slot, index);
            let height = if endpoint == lane.endpoint {
                lane.height
            } else {
                let store = &self.lanes[index];
                store
                    .point(store.pin(None)?, &key(index, endpoint), Selector::Latest)?
                    .ok_or(Failure::Corrupt)?
                    .id
                    .transaction
            };
            *lane = Lane {
                id: info.store_id,
                height,
                endpoint,
            };
        }
        let next = Seal {
            through: last.slot,
            head: Some(last),
            lanes,
        };
        next.check()?;
        Ok(next)
    }

    fn confirm(&self, seal: &Seal, entries: &[(Head, Stored)]) -> Result<()> {
        for (head, stored) in entries {
            let Stored::Complete { prior, command } = stored else {
                return Err(Failure::Invalid);
            };
            let Stored::Complete {
                prior: found,
                command: applied,
            } = self.read(seal, head)?
            else {
                return Err(Failure::Corrupt);
            };
            if found != *prior || applied != *command {
                return Err(Failure::Corrupt);
            }
        }
        Ok(())
    }

    fn persist(&mut self, writes: [Vec<Row>; LANES]) -> Result<()> {
        let ids = self.ids;
        let [x, y] = &mut self.lanes;
        let [left, right] = writes;
        match (left.is_empty(), right.is_empty()) {
            (true, true) => Ok(()),
            (false, true) => Self::commit(x, ids[0], 0, &left),
            (true, false) => Self::commit(y, ids[1], 1, &right),
            (false, false) => thread::scope(|scope| {
                let far = scope.spawn(move || Self::commit(y, ids[1], 1, &right));
                let near = Self::commit(x, ids[0], 0, &left);
                far.join().map_err(|_| Failure::Unavailable)??;
                near
            }),
        }
    }

    fn commit(store: &mut Store, id: StoreId, lane: usize, rows: &[Row]) -> Result<()> {
        let first = rows.first().ok_or(Failure::Invalid)?.slot;
        let request = CommitRequest {
            request_id: format!(
                "band/{}/{first}/{}",
                NAMES[lane],
                digest(&super::encode(&rows)?)
            ),
            mutations: rows
                .iter()
                .map(|row| mutation(lane, row))
                .collect::<Result<Vec<_>>>()?,
        };
        let receipt = store.commit(&request)?;
        if receipt.store_id != id || usize::from(receipt.events) != rows.len() {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }

    fn find(&self, lane: usize, slot: u64, height: Option<u64>) -> Result<Option<Row>> {
        let store = &self.lanes[lane];
        let cut = store.pin(height)?;
        let Some(version) = store.point(cut, &key(lane, slot), Selector::Latest)? else {
            return Ok(None);
        };
        let payload = version.operation.payload().ok_or(Failure::Corrupt)?;
        serde_json::from_str(payload)
            .map(Some)
            .map_err(|_| Failure::Corrupt)
    }
}

/// Ensures the caller's `data` directory exists; pre-existing lanes still fail
/// closed because `Store::create` refuses an authority that is already there.
fn prepare(root: &Path) -> Result<PathBuf> {
    let data = root.join(DATA);
    match fs::create_dir(&data) {
        Ok(()) => {
            fs::File::open(root)
                .and_then(|dir| dir.sync_all())
                .map_err(|_| Failure::Unavailable)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err(Failure::Unavailable),
    }
    if !fs::symlink_metadata(&data)
        .map_err(|_| Failure::Unavailable)?
        .is_dir()
    {
        return Err(Failure::Invalid);
    }
    Ok(data)
}

/// Even slots fill lane `x`, odd slots fill lane `y`.
fn lane_of(slot: u64) -> usize {
    (slot % 2) as usize
}

/// Highest slot at or below `through` that belongs to `lane`.
fn endpoint(through: u64, lane: usize) -> u64 {
    if through % 2 == lane as u64 {
        through
    } else {
        through.saturating_sub(1)
    }
}

fn key(lane: usize, slot: u64) -> String {
    format!("band/{}/{slot}", NAMES[lane])
}

fn mutation(lane: usize, row: &Row) -> Result<Mutation> {
    Ok(Mutation {
        entity: key(lane, row.slot),
        event_time: None,
        operation: Operation::Put {
            payload: super::encode(row)?,
        },
    })
}

/// Validates order and command binding before anything is written.
fn plan(seal: &Seal, entries: &[(Head, Stored)]) -> Result<[Vec<Row>; LANES]> {
    let mut rows: [Vec<Row>; LANES] = [Vec::new(), Vec::new()];
    let mut prior = seal.head.clone();
    for (index, (head, stored)) in entries.iter().enumerate() {
        let slot = seal
            .through
            .checked_add(index as u64)
            .and_then(|slot| slot.checked_add(1))
            .ok_or(Failure::Limit)?;
        if head.slot != slot {
            return Err(Failure::Stale);
        }
        let Stored::Complete {
            prior: bound,
            command,
        } = stored
        else {
            return Err(Failure::Invalid);
        };
        match &prior {
            Some(sealed) if sealed != bound => {
                return Err(if index == 0 {
                    Failure::Stale
                } else {
                    Failure::Corrupt
                });
            }
            None if bound.slot != 0 => return Err(Failure::Corrupt),
            _ => {}
        }
        if bound.advance(command)? != *head {
            return Err(Failure::Corrupt);
        }
        let lane = lane_of(slot);
        rows[lane].push(Row {
            slot,
            lane: u8::try_from(lane).map_err(|_| Failure::Corrupt)?,
            prior: bound.clone(),
            command: command.clone(),
        });
        prior = Some(head.clone());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests;
