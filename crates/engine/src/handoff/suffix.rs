//! Logical publish positions above the last durable serving cut.

#[cfg(test)]
mod tests;

mod frame;

use serde::de::DeserializeOwned;

use super::{Design, Fault, MAX_REPLAY, Phase, Result};
use crate::{Cut, Mutation, Selector, VersionId};
use frame::{advance, catalog, check_version, checkpoint, payload, payload_of, root_state, split};

/// The eight-position takeover cap bounds the suffix too; one publish carries
/// at most seven documents plus its marker.
const ROWS: usize = MAX_REPLAY as usize;
const DOCUMENTS: u16 = 8;
const PUBLISH: &str = "publish/";
const VERSION: &str = "version/";
const SEAL: &str = "seal/";
const ID: &str = "id/";

/// The checked suffix above one durable cut. `objects` belongs to the caller.
pub(super) struct Tail {
    pub(super) base: crate::Cut,
    pub(super) rows: Vec<crate::CommitRequest>,
    pub(super) objects: [Vec<String>; 2],
    pub(super) hits: u64,
    pub(super) examined: u64,
}

impl Tail {
    pub(super) fn new(base: crate::Cut) -> Self {
        Self {
            base,
            rows: Vec::new(),
            objects: [Vec::new(), Vec::new()],
            hits: 0,
            examined: 0,
        }
    }

    pub(super) fn extend(
        &mut self,
        prior: &super::State,
        next: &super::State,
        request: crate::CommitRequest,
    ) -> Result<()> {
        if prior.pin.checkpoint != self.end()
            || prior.pin.domain != self.base.store_id
            || prior.pin.through.checked_add(1) != Some(next.pin.through)
            || prior.profile != next.profile
            || next.pin.epoch != 1
            || next.pin.through.checked_add(2) != Some(next.pin.checkpoint)
        {
            return Err(Fault::Scope);
        }
        let (root, list) = split(&request)?;
        if root.operation.payload() != Some(super::encode(next)?.as_str()) {
            return Err(Fault::Corrupt);
        }
        let seal: super::Seal = list
            .iter()
            .find(|m| m.entity.starts_with(SEAL))
            .and_then(|m| m.operation.payload())
            .and_then(|v| serde_json::from_str(v).ok())
            .ok_or(Fault::Corrupt)?;
        if seal.previous != prior.pin.commitment || seal.previous_left != prior.last_left {
            return Err(Fault::Corrupt);
        }
        for (lane, key) in seal.objects.iter().enumerate() {
            if let Some(key) = key {
                let object = self.objects[lane].last().ok_or(Fault::Corrupt)?;
                if super::digest(object) != *key {
                    return Err(Fault::Corrupt);
                }
            }
        }
        self.push(request)
    }

    fn push(&mut self, request: crate::CommitRequest) -> super::Result<()> {
        let position = checkpoint(&request.request_id)?;
        if position <= self.base.sequence {
            return Err(Fault::Scope);
        }
        let offset = usize::try_from(position - self.base.sequence).map_err(|_| Fault::Limit)?;
        if offset <= self.rows.len() {
            return if self.rows[offset - 1] == request {
                Ok(())
            } else {
                Err(Fault::Mismatch)
            };
        }
        if offset > self.rows.len() + 1 {
            return Err(Fault::Invalid);
        }
        if self.rows.len() >= ROWS {
            return Err(Fault::Limit);
        }
        self.check(&request, position)?;
        self.rows.push(request);
        Ok(())
    }

    /// The durable value at `cut`, merged with the pending positions up to it.
    pub(super) fn at<U: DeserializeOwned>(
        &mut self,
        store: &crate::Store,
        cut: Cut,
        key: &str,
        selector: Selector,
    ) -> super::Result<Option<U>> {
        let sequence = self.checked(cut, key)?;
        if sequence <= self.base.sequence {
            return payload(store.point(cut, key, selector)?);
        }
        let window = usize::try_from(sequence - self.base.sequence).map_err(|_| Fault::Limit)?;
        match selector {
            Selector::Latest => match self.scan(window, key, true)? {
                Some(found) => Ok(Some(found)),
                None => payload(store.point(self.base, key, selector)?),
            },
            Selector::Oldest => {
                let oldest = payload(store.point(self.base, key, selector)?)?;
                if oldest.is_some() {
                    return Ok(oldest);
                }
                self.scan(window, key, false)
            }
            Selector::EventTime(time) => {
                let durable = store.point(self.base, key, selector)?;
                let mut best = match &durable {
                    Some(version) => Some((
                        version.event_time.ok_or(Fault::Corrupt)?,
                        version.id.transaction,
                    )),
                    None => None,
                };
                let mut selected = None;
                for offset in 0..window {
                    self.examined = self.examined.saturating_add(1);
                    let Some((_, entry)) = self.find(offset, key) else {
                        continue;
                    };
                    let Some(effective) = entry.event_time else {
                        continue;
                    };
                    let position = self.position(offset);
                    if effective > time || best.is_some_and(|best| (effective, position) <= best) {
                        continue;
                    }
                    selected = Some(self.pending(offset, key)?.ok_or(Fault::Corrupt)?);
                    best = Some((effective, position));
                }
                if selected.is_some() {
                    self.hits = self.hits.saturating_add(1);
                    return Ok(selected);
                }
                payload(durable)
            }
            Selector::Exact(id) => {
                if id.transaction <= self.base.sequence {
                    return payload(store.point(self.base, key, selector)?);
                }
                if id.transaction > sequence {
                    return Ok(None);
                }
                let offset = usize::try_from(id.transaction - self.base.sequence - 1)
                    .map_err(|_| Fault::Limit)?;
                self.examined = self.examined.saturating_add(1);
                let Some((ordinal, entry)) = self.find(offset, key) else {
                    return Ok(None);
                };
                if u16::try_from(ordinal).ok() != Some(id.ordinal) {
                    return Ok(None);
                }
                let found: U = payload_of(entry, key, self.slot(offset)?)?;
                self.hits = self.hits.saturating_add(1);
                Ok(Some(found))
            }
        }
    }

    /// Exact paged catalog history over the durable base and the suffix.
    pub(super) fn history(
        &mut self,
        store: &crate::Store,
        cut: Cut,
        key: &str,
        after: u64,
        limits: crate::PageLimits,
    ) -> super::Result<crate::Page<crate::Version, u64>> {
        limits.validate()?;
        let sequence = self.checked(cut, key)?;
        if after > sequence {
            return Err(Fault::Invalid);
        }
        if sequence <= self.base.sequence {
            return Ok(store.history(cut, key, after, limits)?);
        }
        let mut page = store.history(self.base, key, after.min(self.base.sequence), limits)?;
        if page.next.is_some() {
            page.cut = cut;
            return Ok(page);
        }
        let mut bytes = 0;
        for version in &page.items {
            bytes += crate::frame::canonical_size(version)?;
        }
        let window = usize::try_from(sequence - self.base.sequence).map_err(|_| Fault::Limit)?;
        let start =
            usize::try_from(after.saturating_sub(self.base.sequence)).map_err(|_| Fault::Limit)?;
        let mut predecessor = page.items.last().map(|version| version.id);
        for offset in (0..start).rev() {
            self.examined += 1;
            if let Some((ordinal, entry)) = self.find(offset, key) {
                check_version(
                    key,
                    entry.operation.payload().ok_or(Fault::Corrupt)?,
                    self.slot(offset)?,
                )?;
                predecessor = Some(VersionId {
                    transaction: self.position(offset),
                    ordinal: ordinal as u16,
                });
                break;
            }
        }
        if predecessor.is_none() {
            predecessor = store.point(self.base, key, Selector::Latest)?.map(|v| v.id);
        }
        let mut examined = page.examined;
        let mut decoded = page.decoded_bytes;
        let mut more = false;
        for offset in start..window {
            self.examined += 1;
            let position = self.position(offset);
            let Some((ordinal, entry)) = self.find(offset, key) else {
                continue;
            };
            let allowed = page.items.len() < limits.rows && examined < limits.examined;
            examined += usize::from(allowed);
            if !allowed {
                more = true;
                break;
            }
            let text = entry.operation.payload().ok_or(Fault::Corrupt)?;
            check_version(key, text, self.slot(offset)?)?;
            let version = crate::Version {
                id: VersionId {
                    transaction: position,
                    ordinal: u16::try_from(ordinal).map_err(|_| Fault::Limit)?,
                },
                entity: key.to_owned(),
                event_time: entry.event_time,
                predecessor,
                prior_live: None,
                operation: crate::Operation::Put {
                    payload: text.to_owned(),
                },
            };
            let size = crate::frame::canonical_size(&version)?;
            if page.items.is_empty() && size > limits.bytes {
                return Err(Fault::Limit);
            }
            if size > limits.bytes.saturating_sub(bytes) {
                more = true;
                break;
            }
            bytes += size;
            decoded += size;
            predecessor = Some(version.id);
            page.items.push(version);
            self.hits += 1;
        }
        let next = if more {
            Some(
                page.items
                    .last()
                    .map(|version| version.id.transaction)
                    .ok_or(Fault::Limit)?,
            )
        } else {
            None
        };
        Ok(crate::Page {
            cut,
            items: page.items,
            next,
            examined,
            decoded_bytes: decoded,
        })
    }

    fn check(&self, request: &crate::CommitRequest, position: u64) -> Result<()> {
        request.validate_shape()?;
        let (root, list) = split(request)?;
        let state = root_state(root)?;
        if state.pin.domain != self.base.store_id {
            return Err(Fault::Scope);
        }
        if state.pin.checkpoint != position
            || state.arm != Design::Batch
            || state.profile.is_none()
            || state.pin.epoch == 0
            || !matches!(state.phase, Phase::Active)
            || state.pin.through != state.pin.group
        {
            return Err(Fault::Invalid);
        }
        let previous = self
            .rows
            .last()
            .map(|row| split(row).and_then(|(root, _)| root_state(root)))
            .transpose()?;
        let step = advance(previous.as_ref(), &state)?;
        catalog(list, state.pin.through, &state, previous.as_ref(), step)
    }

    /// Visit held positions newest- or oldest-first, stopping at the key.
    fn scan<U: DeserializeOwned>(
        &mut self,
        window: usize,
        key: &str,
        newest: bool,
    ) -> Result<Option<U>> {
        for step in 0..window {
            let offset = if newest { window - step - 1 } else { step };
            self.examined = self.examined.saturating_add(1);
            if let Some(found) = self.pending(offset, key)? {
                self.hits = self.hits.saturating_add(1);
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    fn checked(&self, cut: Cut, key: &str) -> Result<u64> {
        if key.is_empty() || key.len() > crate::MAX_ID_BYTES {
            return Err(Fault::Invalid);
        }
        if cut.store_id != self.base.store_id || cut.sequence > self.end() {
            return Err(Fault::Scope);
        }
        Ok(cut.sequence)
    }

    fn end(&self) -> u64 {
        self.base.sequence.saturating_add(self.rows.len() as u64)
    }

    fn position(&self, offset: usize) -> u64 {
        self.base.sequence + offset as u64 + 1
    }

    fn find(&self, offset: usize, key: &str) -> Option<(usize, &Mutation)> {
        self.rows
            .get(offset)?
            .mutations
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.entity == key)
    }

    fn pending<U: DeserializeOwned>(&self, offset: usize, key: &str) -> Result<Option<U>> {
        match self.find(offset, key) {
            Some((_, entry)) => payload_of(entry, key, self.slot(offset)?).map(Some),
            None => Ok(None),
        }
    }

    /// The logical position a held frame publishes, from its control state.
    fn slot(&self, offset: usize) -> Result<u64> {
        let row = self.rows.get(offset).ok_or(Fault::Corrupt)?;
        Ok(root_state(split(row)?.0)?.pin.through)
    }
}
