use super::catalog::{self, Layer, Snapshot, TIMES, VERSIONS};
use super::{BranchCut, BranchOrder, BranchTransaction, BranchVersion};
use crate::error::StorageResult;
use crate::read::{check_endpoint, history_endpoint};
use crate::schema::{ENTITIES, HISTORY};
use crate::types::validate_id;
use crate::{Error, Result, Selector, Store, StoreId, Transaction, Version, VersionId, frame};
use serde::{Deserialize, Serialize};
use std::ops::Bound::{Excluded, Included, Unbounded};

mod pages;

pub(super) const DECODE_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalFrame {
    pub branch_id: StoreId,
    pub order: BranchOrder,
    pub transaction: Transaction,
}

impl Snapshot {
    pub(crate) fn load(&self, seq: u64, decoded: &mut usize) -> Result<(Transaction, BranchOrder)> {
        self.load_inner(seq, decoded, false)
    }

    fn load_inner(
        &self,
        seq: u64,
        decoded: &mut usize,
        sparse: bool,
    ) -> Result<(Transaction, BranchOrder)> {
        let owner = self.layer(seq)?;
        let mut charge = |bytes: &[u8]| -> Result<()> {
            let n = frame::declared_size(bytes)?;
            if n > DECODE_LIMIT - *decoded {
                return Err(Error::Limit("branch read exceeds decoded byte budget"));
            }
            *decoded += n;
            Ok(())
        };
        if owner.serial == 0 {
            let frames = self.main_frames()?;
            let raw = if sparse {
                frames.sparse(seq)?
            } else {
                frames.get(seq)?
            };
            charge(raw.value())?;
            let group = frame::decode(raw.value(), self.main.store_id, seq)?;
            return Ok((
                group,
                BranchOrder {
                    main: seq,
                    serial: 0,
                },
            ));
        }
        let table = self.read.open_table(catalog::FRAMES).storage()?;
        let raw = table
            .get((owner.serial, seq))
            .storage()?
            .ok_or(Error::Corrupt("branch frame missing"))?;
        charge(raw.value())?;
        let local: LocalFrame = catalog::decode(raw.value())?;
        if local.branch_id != owner.id
            || local.order.serial <= owner.serial
            || local.order.serial > self.header.serial()?
            || local.order.main > self.main.head
        {
            return Err(Error::Corrupt("branch frame origin or order mismatch"));
        }
        frame::validate_decoded(&local.transaction, self.main.store_id, seq)?;
        Ok((local.transaction, local.order))
    }

    pub(super) fn transaction(&self, seq: u64, decoded: &mut usize) -> Result<BranchTransaction> {
        let (group, order) = self.load(seq, decoded)?;
        let owner = self.layer(seq)?;
        Ok(BranchTransaction {
            store_id: self.main.store_id,
            origin: owner.name.clone(),
            origin_id: owner.id,
            order,
            sequence: seq,
            request_id: group.request_id,
            events: group
                .events
                .into_iter()
                .map(|v| self.label(v))
                .collect::<Result<_>>()?,
        })
    }

    fn endpoint(&self, owner: &Layer, entity: &str, latest: bool) -> Result<Option<VersionId>> {
        if owner.through <= owner.start {
            return Ok(None);
        }
        if owner.serial == 0 {
            let history = self.read.open_table(HISTORY).storage()?;
            let result = history_endpoint(&history, entity, owner.through, latest)?;
            let row = self
                .read
                .open_table(ENTITIES)
                .storage()?
                .get(entity)
                .storage()?
                .map(|r| r.value());
            check_endpoint(
                row,
                result,
                owner.through,
                if latest {
                    Selector::Latest
                } else {
                    Selector::Oldest
                },
            )?;
            return Ok(result);
        }
        let history = self.read.open_table(VERSIONS).storage()?;
        let mut rows = history
            .range((owner.serial, entity, owner.start + 1)..=(owner.serial, entity, owner.through))
            .storage()?;
        let row = if latest {
            rows.next_back()
        } else {
            rows.next()
        };
        Ok(row.transpose().storage()?.map(|(k, v)| VersionId {
            transaction: k.value().2,
            ordinal: v.value(),
        }))
    }

    pub(super) fn latest(&self, entity: &str) -> Result<Option<VersionId>> {
        for layer in &self.layers {
            if let Some(id) = self.endpoint(layer, entity, true)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub(super) fn oldest(&self, entity: &str) -> Result<Option<VersionId>> {
        for layer in self.layers.iter().rev() {
            if let Some(id) = self.endpoint(layer, entity, false)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub(super) fn version(
        &self,
        id: VersionId,
        entity: &str,
        decoded: &mut usize,
    ) -> Result<Version> {
        self.selected(id, entity, decoded, false)
    }

    fn selected(
        &self,
        id: VersionId,
        entity: &str,
        decoded: &mut usize,
        sparse: bool,
    ) -> Result<Version> {
        let (group, _) = self.load_inner(id.transaction, decoded, sparse)?;
        group
            .events
            .into_iter()
            .nth(usize::from(id.ordinal))
            .filter(|v| v.entity == entity && v.id == id)
            .ok_or(Error::Corrupt("branch history and version disagree"))
    }

    pub(super) fn point(
        &self,
        entity: &str,
        selector: Selector,
        decoded: &mut usize,
    ) -> Result<Option<Version>> {
        let mut effective = None;
        let id = match selector {
            Selector::Exact(id) => {
                if !(1..=self.cut.sequence).contains(&id.transaction) {
                    return Ok(None);
                }
                let (group, _) = self.load_inner(id.transaction, decoded, true)?;
                return Ok(group
                    .events
                    .into_iter()
                    .nth(usize::from(id.ordinal))
                    .filter(|v| v.entity == entity));
            }
            Selector::Latest => self.latest(entity)?,
            Selector::Oldest => self.oldest(entity)?,
            Selector::EventTime(t) => {
                super::temporal::state_at(self, entity, t, decoded)?.map(|(id, when)| {
                    effective = Some(when);
                    id
                })
            }
        };
        let Some(id) = id else { return Ok(None) };
        let version = self.selected(id, entity, decoded, true)?;
        if effective.is_some() && version.event_time != effective {
            return Err(Error::Corrupt("branch effective-time index mismatch"));
        }
        Ok(Some(version))
    }

    /// Merge the first distinct key in each segment, skipping whole version chains.
    pub(super) fn next_key(&self, start: &str, after: Option<&str>) -> Result<Option<String>> {
        let mut best = None;
        for layer in &self.layers {
            if layer.through <= layer.start {
                continue;
            }
            let candidate = if layer.serial == 0 {
                let table = self.read.open_table(HISTORY).storage()?;
                let lower = after.map_or(Included((start, 0)), |s| Excluded((s, u64::MAX)));
                table
                    .range((lower, Unbounded))
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                    .map(|(key, _)| key.value().0.to_owned())
            } else {
                let table = self.read.open_table(VERSIONS).storage()?;
                let lower = after.map_or(Included((layer.serial, start, 0)), |s| {
                    Excluded((layer.serial, s, u64::MAX))
                });
                table
                    .range((lower, Unbounded))
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                    .filter(|(key, _)| key.value().0 == layer.serial)
                    .map(|(key, _)| key.value().1.to_owned())
            };
            if let Some(key) = candidate
                && best.as_ref().is_none_or(|old| &key < old)
            {
                best = Some(key);
            }
        }
        Ok(best)
    }

    pub(super) fn next_version(&self, entity: &str, after: u64) -> Result<Option<VersionId>> {
        for layer in self.layers.iter().rev() {
            let lower = after.max(layer.start);
            if lower >= layer.through {
                continue;
            }
            if layer.serial == 0 {
                let table = self.read.open_table(HISTORY).storage()?;
                if let Some((k, v)) = table
                    .range((entity, lower + 1)..=(entity, layer.through))
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                {
                    return Ok(Some(VersionId {
                        transaction: k.value().1,
                        ordinal: v.value(),
                    }));
                }
            } else {
                let table = self.read.open_table(VERSIONS).storage()?;
                if let Some((k, v)) = table
                    .range(
                        (layer.serial, entity, lower + 1)..=(layer.serial, entity, layer.through),
                    )
                    .storage()?
                    .next()
                    .transpose()
                    .storage()?
                {
                    return Ok(Some(VersionId {
                        transaction: k.value().2,
                        ordinal: v.value(),
                    }));
                }
            }
        }
        Ok(None)
    }
}

impl Store {
    pub fn branch_point(
        &self,
        cut: &BranchCut,
        entity: &str,
        selector: Selector,
    ) -> Result<Option<BranchVersion>> {
        validate_id(entity)?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            view.point(entity, selector, &mut 0)?
                .map(|v| view.label(v))
                .transpose()
        })
    }
}
