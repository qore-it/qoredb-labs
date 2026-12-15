//! A reversible sealed transaction. Event IDs follow from sequence and order.
use super::*;
use crate::{MAX_ID_BYTES, Operation, Version, VersionId};

pub(super) const CODEC: u8 = 2;
const TIMED: u8 = 4;
const PREDECESSOR: u8 = 8;
const PRIOR_LIVE: u8 = 16;

pub(crate) fn is_compact(stored: &[u8]) -> bool {
    stored.get(4) == Some(&CODEC) && stored.starts_with(MAGIC)
}

fn id(bytes: &mut Vec<u8>, name: &str) {
    bytes.extend_from_slice(&(name.len() as u16).to_be_bytes());
    bytes.extend_from_slice(name.as_bytes());
}

pub(super) fn encode(tx: &Transaction) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&tx.store_id.0);
    bytes.extend_from_slice(&tx.sequence.to_be_bytes());
    bytes.extend_from_slice(&(tx.events.len() as u16).to_be_bytes());
    id(&mut bytes, &tx.request_id);
    for event in &tx.events {
        let (mut flags, value) = match &event.operation {
            Operation::Put { payload } => (0, payload),
            Operation::Delete { reason } => (1, reason),
            Operation::Restore { payload } => (2, payload),
        };
        if event.event_time.is_some() {
            flags |= TIMED;
        }
        if event.predecessor.is_some() {
            flags |= PREDECESSOR;
        }
        if event.prior_live.is_some() {
            flags |= PRIOR_LIVE;
        }
        bytes.push(flags);
        id(&mut bytes, &event.entity);
        if let Some(t) = event.event_time {
            bytes.extend_from_slice(&t.to_be_bytes());
        }
        for link in [event.predecessor, event.prior_live].into_iter().flatten() {
            bytes.extend_from_slice(&link.transaction.to_be_bytes());
            bytes.extend_from_slice(&link.ordinal.to_be_bytes());
        }
        bytes.extend_from_slice(&(value.len() as u32).to_be_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }
    bytes
}

pub(crate) fn candidate(tx: &Transaction, original: &[u8]) -> Result<Option<Vec<u8>>> {
    let body = encode(tx);
    if HEADER + body.len() + HASH >= original.len() {
        return Ok(None);
    }
    let stored = envelope(CODEC, declared_size(original)?, &body);
    let round_trip = super::decode(&stored, tx.store_id, tx.sequence)?;
    if round_trip != *tx || canonical(&round_trip)?.as_slice() != unpack(original)?.as_ref() {
        return Err(Error::Corrupt("compact frame round-trip mismatch"));
    }
    Ok(Some(stored))
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, rest) = self
            .0
            .split_at_checked(n)
            .ok_or(Error::Corrupt("truncated compact transaction"))?;
        self.0 = rest;
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("fixed field"))
    }

    fn text(&mut self, n: usize, max: usize) -> Result<String> {
        if n > max {
            return Err(Error::Corrupt("oversized compact field"));
        }
        std::str::from_utf8(self.take(n)?)
            .map(str::to_owned)
            .map_err(|_| Error::Corrupt("invalid compact text"))
    }

    fn id(&mut self) -> Result<String> {
        let len = u16::from_be_bytes(self.fixed()?);
        self.text(usize::from(len), MAX_ID_BYTES)
    }

    fn link(&mut self, present: bool) -> Result<Option<VersionId>> {
        if !present {
            return Ok(None);
        }
        Ok(Some(VersionId {
            transaction: u64::from_be_bytes(self.fixed()?),
            ordinal: u16::from_be_bytes(self.fixed()?),
        }))
    }
}

pub(super) fn decode(body: &[u8]) -> Result<Transaction> {
    let mut c = Cursor(body);
    let store_id = StoreId(c.fixed()?);
    let sequence = u64::from_be_bytes(c.fixed()?);
    let count = usize::from(u16::from_be_bytes(c.fixed()?));
    if !(1..=MAX_MUTATIONS).contains(&count) {
        return Err(Error::Corrupt("invalid compact event count"));
    }
    let request_id = c.id()?;
    let mut events = Vec::with_capacity(count);
    for ordinal in 0..count {
        let [flags] = c.fixed()?;
        if flags & !31 != 0 || flags & 3 == 3 {
            return Err(Error::Corrupt("invalid compact operation flags"));
        }
        let entity = c.id()?;
        let event_time = if flags & TIMED != 0 {
            Some(i64::from_be_bytes(c.fixed()?))
        } else {
            None
        };
        let predecessor = c.link(flags & PREDECESSOR != 0)?;
        let prior_live = c.link(flags & PRIOR_LIVE != 0)?;
        let len = u32::from_be_bytes(c.fixed()?) as usize;
        let value = c.text(len, MAX_VALUE_BYTES)?;
        let operation = match flags & 3 {
            0 => Operation::Put { payload: value },
            1 => Operation::Delete { reason: value },
            2 => Operation::Restore { payload: value },
            _ => unreachable!("checked operation"),
        };
        events.push(Version {
            id: VersionId {
                transaction: sequence,
                ordinal: ordinal as u16,
            },
            entity,
            event_time,
            predecessor,
            prior_live,
            operation,
        });
    }
    if !c.0.is_empty() {
        return Err(Error::Corrupt("trailing compact transaction bytes"));
    }
    Ok(Transaction {
        store_id,
        sequence,
        request_id,
        events,
    })
}

#[cfg(test)]
mod tests;
