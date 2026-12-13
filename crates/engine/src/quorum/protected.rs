//! Immutable Frontier batches. Only the main ledger can attest acceptance.

use std::path::Path;

use super::codec::Stored;
use super::{Failure, Head, MAX_TAIL, Result, encode};
use crate::handoff::owner::digest;
use crate::{CommitRequest, Mutation, Operation, RecoveryMode, Selector, Store, StoreId};

const PREFIX: &str = "vote/";
const DIGEST_BYTES: usize = 64;
const DATA: &str = "batch";

#[cfg(test)]
mod tests;

struct Vote {
    payload: String,
    prior: Head,
    next: Head,
}

pub(super) struct Protected {
    id: StoreId,
    store: Store,
}

impl Protected {
    pub(super) fn create(root: &Path) -> Result<StoreId> {
        let store = Store::create_with_recovery(
            root.join(DATA),
            super::storage::OPTIONS,
            RecoveryMode::AllocatorSnapshot,
        )?;
        let info = store.info()?;
        if info.recovery_mode != RecoveryMode::AllocatorSnapshot {
            return Err(Failure::Corrupt);
        }
        Ok(info.store_id)
    }

    pub(super) fn open(root: &Path, id: StoreId) -> Result<Self> {
        let store = Store::open_without_full_repair(root.join(DATA), super::storage::OPTIONS)?;
        let info = store.info()?;
        if info.store_id != id || info.recovery_mode != RecoveryMode::AllocatorSnapshot {
            return Err(Failure::Corrupt);
        }
        Ok(Self { id, store })
    }

    /// Move complete votes into immutable storage. Deduplicate by digest, not slot.
    pub(super) fn stage(&mut self, entries: &mut Vec<Mutation>) -> Result<bool> {
        let mut found = Vec::new();
        for entry in entries.iter() {
            if let Some(key) = entry.entity.strip_prefix(PREFIX) {
                if found.len() >= MAX_TAIL as usize {
                    return Err(Failure::Limit);
                }
                found.push(parse(key, entry)?);
            }
        }
        if found.is_empty() {
            return Ok(false);
        }
        let novel = self.novel(chain(found)?)?;
        let wrote = !novel.is_empty();
        if wrote {
            self.write(novel)?;
        }
        entries.retain(|m| !m.entity.starts_with(PREFIX));
        Ok(wrote)
    }

    pub(super) fn load(&self, head: &Head) -> Result<Stored> {
        if !is_digest(&head.digest) {
            return Err(Failure::Invalid);
        }
        let cut = self.store.pin(None)?;
        if cut.store_id != self.id {
            return Err(Failure::Corrupt);
        }
        let row = format!("{PREFIX}{}", head.digest);
        let version = self
            .store
            .point(cut, &row, Selector::Latest)?
            .ok_or(Failure::Corrupt)?;
        let Operation::Put { payload } = version.operation else {
            return Err(Failure::Corrupt);
        };
        let stored: Stored = serde_json::from_str(&payload).map_err(|_| Failure::Corrupt)?;
        let Stored::Complete { prior, command } = &stored else {
            return Err(Failure::Corrupt);
        };
        if encode(&stored)? != payload {
            return Err(Failure::Corrupt);
        }
        if prior.advance(command)? != *head {
            return Err(Failure::Corrupt);
        }
        Ok(stored)
    }

    pub(super) fn frames(&self) -> Result<u64> {
        let info = self.store.info()?;
        if info.store_id != self.id {
            return Err(Failure::Corrupt);
        }
        Ok(info.stored_frame_bytes)
    }

    fn novel(&self, votes: Vec<Vote>) -> Result<Vec<(String, String)>> {
        let cut = self.store.pin(None)?;
        if cut.store_id != self.id {
            return Err(Failure::Corrupt);
        }
        let mut novel = Vec::new();
        for vote in votes {
            let row = format!("{PREFIX}{}", vote.next.digest);
            match self.store.point(cut, &row, Selector::Latest)? {
                Some(version) => {
                    let Operation::Put { payload } = version.operation else {
                        return Err(Failure::Corrupt);
                    };
                    if payload != vote.payload {
                        return Err(Failure::Corrupt);
                    }
                }
                None => novel.push((row, vote.payload)),
            }
        }
        Ok(novel)
    }

    fn write(&mut self, rows: Vec<(String, String)>) -> Result<()> {
        let request = CommitRequest {
            request_id: format!("protect/{}", digest(&encode(&rows)?)),
            mutations: rows
                .into_iter()
                .map(|(entity, payload)| Mutation {
                    entity,
                    event_time: None,
                    operation: Operation::Put { payload },
                })
                .collect(),
        };
        let receipt = self.store.commit(&request)?;
        if receipt.store_id != self.id || usize::from(receipt.events) != request.mutations.len() {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }
}

fn parse(key: &str, entry: &Mutation) -> Result<Vote> {
    if !is_digest(key) || entry.event_time.is_some() {
        return Err(Failure::Invalid);
    }
    let Operation::Put { payload } = &entry.operation else {
        return Err(Failure::Invalid);
    };
    let stored: Stored = serde_json::from_str(payload).map_err(|_| Failure::Corrupt)?;
    let Stored::Complete { prior, command } = &stored else {
        return Err(Failure::Invalid);
    };
    if encode(&stored)? != *payload {
        return Err(Failure::Corrupt);
    }
    let next = prior.advance(command)?;
    if next.digest != key {
        return Err(Failure::Corrupt);
    }
    Ok(Vote {
        payload: payload.clone(),
        prior: prior.clone(),
        next,
    })
}

fn chain(mut votes: Vec<Vote>) -> Result<Vec<Vote>> {
    votes.sort_by_key(|v| v.next.slot);
    votes.dedup_by(|a, b| a.payload == b.payload);
    for pair in votes.windows(2) {
        if pair[0].next != pair[1].prior {
            return Err(Failure::Corrupt);
        }
    }
    Ok(votes)
}

fn is_digest(key: &str) -> bool {
    key.len() == DIGEST_BYTES
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
