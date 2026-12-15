use std::ops::Bound::{Excluded, Included, Unbounded};

use redb::{Database, ReadOnlyTable, ReadTransaction, ReadableDatabase};

use crate::error::StorageResult;
use crate::frame;
use crate::partition::Frames;
use crate::schema::{self, ENTITIES, HISTORY, TIME};
use crate::two_unit::{self, Extents};
use crate::types::{MAX_EXAMINED, validate_id};
use crate::{
    Cut, Error, Page, PageLimits, Result, Selector, Store, Transaction, Version, VersionId,
};

const MAX_PAGE_DECODED_BYTES: usize = 64 * 1024 * 1024;

impl Store {
    pub fn point(&self, cut: Cut, entity: &str, selector: Selector) -> Result<Option<Version>> {
        validate_id(entity)?;
        if self.extents.is_none() && matches!(selector, Selector::EventTime(_)) {
            return Ok(self
                .branch_point(&cut.into(), entity, selector)?
                .map(|item| item.version));
        }
        self.observe(|| {
            let tx = self.snapshot(cut)?;
            let frames = Frames::open(&tx, self.tier.as_ref())?;
            if let Selector::Exact(id) = selector {
                if !(1..=cut.sequence).contains(&id.transaction) {
                    return Ok(None);
                }
                let raw = frames.sparse(id.transaction)?;
                return Ok(two_unit::decode(
                    self.extents.as_deref(),
                    raw.value(),
                    cut.store_id,
                    id.transaction,
                )?
                .events
                .into_iter()
                .nth(usize::from(id.ordinal))
                .filter(|version| version.entity == entity));
            }
            let (id, effective) = match selector {
                Selector::Latest | Selector::Oldest => {
                    let history = tx.open_table(HISTORY).storage()?;
                    let endpoint = history_endpoint(
                        &history,
                        entity,
                        cut.sequence,
                        selector == Selector::Latest,
                    )?;
                    let entities = tx.open_table(ENTITIES).storage()?;
                    let indexed = entities.get(entity).storage()?.map(|value| value.value());
                    check_endpoint(indexed, endpoint, cut.sequence, selector)?;
                    (endpoint, None)
                }
                Selector::EventTime(time) => match event_at(&tx, cut, entity, time)? {
                    Some((id, effective)) => (Some(id), Some(effective)),
                    None => (None, None),
                },
                Selector::Exact(_) => unreachable!("handled separately"),
            };
            let Some(id) = id else { return Ok(None) };
            let raw = frames.sparse(id.transaction)?;
            let version = located_version(self.extents.as_deref(), raw.value(), cut, id, entity)?;
            if effective.is_some() && version.event_time != effective {
                return Err(Error::Corrupt("time index and authority disagree"));
            }
            Ok(Some(version))
        })
    }

    pub fn deleted_content(
        &self,
        cut: Cut,
        entity: &str,
    ) -> Result<Option<(Version, Option<Version>)>> {
        let Some(marker) = self
            .point(cut, entity, Selector::Latest)?
            .filter(|version| version.operation.is_deleted())
        else {
            return Ok(None);
        };
        let content = self.observe(|| {
            marker
                .prior_live
                .map(|id| {
                    self.point(cut, entity, Selector::Exact(id))?
                        .filter(|version| !version.operation.is_deleted())
                        .ok_or(Error::Corrupt("deletion references missing live content"))
                })
                .transpose()
        })?;
        Ok(Some((marker, content)))
    }

    pub fn feed(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<Page<Transaction, u64>> {
        limits.validate()?;
        check_after(cut, after)?;
        self.observe(|| {
            feed_snapshot(
                &self.snapshot(cut)?,
                self.extents.as_deref(),
                self.tier.as_ref(),
                cut,
                after,
                limits,
            )
        })
    }

    pub fn history(
        &self,
        cut: Cut,
        entity: &str,
        after: u64,
        limits: PageLimits,
    ) -> Result<Page<Version, u64>> {
        validate_id(entity)?;
        limits.validate()?;
        check_after(cut, after)?;
        self.observe(|| {
            let tx = self.snapshot(cut)?;
            let history = tx.open_table(HISTORY).storage()?;
            let frames = Frames::open(&tx, self.tier.as_ref())?;
            let mut page = PageBuild::new(cut, limits, Some(after));
            for row in history
                .range((Excluded((entity, after)), Included((entity, cut.sequence))))
                .storage()?
            {
                if !page.visit() {
                    return Ok(page.finish(true));
                }
                let (key, ordinal) = row.storage()?;
                let id = VersionId {
                    transaction: key.value().1,
                    ordinal: ordinal.value(),
                };
                let raw = frames.get(id.transaction)?;
                let extents = self.extents.as_deref();
                if !page.charge_decode(two_unit::declared_size(extents, raw.value())?) {
                    return Ok(page.finish(true));
                }
                let version = located_version(extents, raw.value(), cut, id, entity)?;
                let bytes = frame::canonical_size(&version)?;
                if !page.can_return(bytes)? {
                    return Ok(page.finish(true));
                }
                page.push(version, bytes, id.transaction);
            }
            Ok(page.finish(false))
        })
    }

    pub fn range(
        &self,
        cut: Cut,
        after: Option<&str>,
        limits: PageLimits,
    ) -> Result<Page<Version, String>> {
        if let Some(key) = after {
            validate_id(key)?;
        }
        limits.validate()?;
        self.observe(|| self.range_inner(cut, after.map_or(Unbounded, Excluded), Unbounded, limits))
    }

    pub(crate) fn read_interval(&self, cut: Cut, start: &str, end: &str) -> Result<Vec<Version>> {
        let limits = PageLimits {
            rows: crate::MAX_MUTATIONS,
            bytes: crate::types::MAX_RETURN_BYTES,
            examined: MAX_EXAMINED,
        };
        self.observe(|| {
            let page = self.range_inner(cut, Included(start), Excluded(end), limits)?;
            if page.next.is_some() {
                return Err(Error::Limit("transaction range exceeds one bounded page"));
            }
            Ok(page.items)
        })
    }

    fn range_inner(
        &self,
        cut: Cut,
        start: std::ops::Bound<&str>,
        end: std::ops::Bound<&str>,
        limits: PageLimits,
    ) -> Result<Page<Version, String>> {
        let tx = self.snapshot(cut)?;
        let entities = tx.open_table(ENTITIES).storage()?;
        let history = tx.open_table(HISTORY).storage()?;
        let frames = Frames::open(&tx, self.tier.as_ref())?;
        let resume = match start {
            Included(key) | Excluded(key) => Some(key.to_owned()),
            Unbounded => None,
        };
        let mut page = PageBuild::new(cut, limits, resume);
        for row in entities.range::<&str>((start, end)).storage()? {
            if !page.visit() {
                return Ok(page.finish(true));
            }
            let (key, value) = row.storage()?;
            let entity = key.value();
            let (first, last, ordinal, _, _) = value.value();
            if first == 0 || first > last {
                return Err(Error::Corrupt("invalid entity visibility metadata"));
            }
            if first > cut.sequence {
                page.resume = Some(entity.to_owned());
                continue;
            }
            let id = if last <= cut.sequence {
                VersionId {
                    transaction: last,
                    ordinal,
                }
            } else {
                history_endpoint(&history, entity, cut.sequence, true)?
                    .ok_or(Error::Corrupt("entity has no version within its first cut"))?
            };
            let raw = frames.get(id.transaction)?;
            let extents = self.extents.as_deref();
            if !page.charge_decode(two_unit::declared_size(extents, raw.value())?) {
                return Ok(page.finish(true));
            }
            let version = located_version(extents, raw.value(), cut, id, entity)?;
            if version.operation.is_deleted() {
                page.resume = Some(entity.to_owned());
                continue;
            }
            let bytes = frame::canonical_size(&version)?;
            if !page.can_return(bytes)? {
                return Ok(page.finish(true));
            }
            page.push(version, bytes, entity.to_owned());
        }
        Ok(page.finish(false))
    }

    fn snapshot(&self, cut: Cut) -> Result<ReadTransaction> {
        snapshot_at(&self.db, cut)
    }
}

pub(crate) fn snapshot_at(db: &Database, cut: Cut) -> Result<ReadTransaction> {
    let tx = db.begin_read().storage()?;
    let info = schema::read_info(&tx)?;
    if info.store_id != cut.store_id || cut.sequence > info.head {
        return Err(Error::Invalid("cut belongs to another store or the future"));
    }
    Ok(tx)
}

pub(crate) fn feed_snapshot(
    tx: &ReadTransaction,
    extents: Option<&Extents>,
    tier: Option<&crate::tier::Tier>,
    cut: Cut,
    after: u64,
    limits: PageLimits,
) -> Result<Page<Transaction, u64>> {
    let frames = Frames::open(tx, tier)?;
    feed_frames(&frames, extents, cut, after, limits)
}

pub(crate) fn feed_frames(
    frames: &Frames,
    extents: Option<&Extents>,
    cut: Cut,
    after: u64,
    limits: PageLimits,
) -> Result<Page<Transaction, u64>> {
    let mut page = PageBuild::new(cut, limits, Some(after));
    let mut sequence = after;
    while sequence < cut.sequence {
        if !page.visit() {
            return Ok(page.finish(true));
        }
        let candidate = sequence + 1;
        let raw = frames.get(candidate)?;
        let bytes = two_unit::declared_size(extents, raw.value())?;
        if !page.can_return(bytes)? || !page.charge_decode(bytes) {
            return Ok(page.finish(true));
        }
        let tx = two_unit::decode(extents, raw.value(), cut.store_id, candidate)?;
        page.push(tx, bytes, candidate);
        sequence = candidate;
    }
    Ok(page.finish(false))
}

pub(crate) fn check_after(cut: Cut, after: u64) -> Result<()> {
    if after > cut.sequence {
        return Err(Error::Invalid("cursor is beyond this cut"));
    }
    Ok(())
}

pub(crate) fn history_endpoint(
    history: &ReadOnlyTable<(&str, u64), u16>,
    entity: &str,
    through: u64,
    latest: bool,
) -> Result<Option<VersionId>> {
    if through == 0 {
        return Ok(None);
    }
    let mut range = history.range((entity, 1)..=(entity, through)).storage()?;
    let row = if latest {
        range.next_back()
    } else {
        range.next()
    };
    Ok(row.transpose().storage()?.map(|(key, ordinal)| VersionId {
        transaction: key.value().1,
        ordinal: ordinal.value(),
    }))
}

pub(crate) fn check_endpoint(
    indexed: Option<schema::EntityRow>,
    endpoint: Option<VersionId>,
    through: u64,
    selector: Selector,
) -> Result<()> {
    let consistent = match indexed {
        None => endpoint.is_none(),
        Some((first, _, _, _, _)) if first > through => endpoint.is_none(),
        Some((first, last, ordinal, _, _)) => endpoint.is_some_and(|found| {
            first > 0
                && first <= found.transaction
                && found.transaction <= last
                && if selector == Selector::Oldest {
                    found.transaction == first
                } else if last <= through {
                    (found.transaction, found.ordinal) == (last, ordinal)
                } else {
                    true
                }
        }),
    };
    if !consistent {
        return Err(Error::Corrupt("history and entity indexes disagree"));
    }
    Ok(())
}

fn event_at(
    tx: &ReadTransaction,
    cut: Cut,
    entity: &str,
    time: i64,
) -> Result<Option<(VersionId, i64)>> {
    let index = tx.open_table(TIME).storage()?;
    for (checked, row) in index
        .range((entity, i64::MIN, 0)..=(entity, time, u64::MAX))
        .storage()?
        .rev()
        .enumerate()
    {
        if checked == MAX_EXAMINED {
            return Err(Error::Limit(
                "effective-time point exceeds candidate budget",
            ));
        }
        let (key, ordinal) = row.storage()?;
        let (_, effective, seq) = key.value();
        if seq <= cut.sequence {
            return Ok(Some((
                VersionId {
                    transaction: seq,
                    ordinal: ordinal.value(),
                },
                effective,
            )));
        }
    }
    Ok(None)
}

fn located_version(
    extents: Option<&Extents>,
    raw: &[u8],
    cut: Cut,
    id: VersionId,
    entity: &str,
) -> Result<Version> {
    two_unit::decode(extents, raw, cut.store_id, id.transaction)?
        .events
        .into_iter()
        .nth(usize::from(id.ordinal))
        .filter(|version| version.id == id && version.entity == entity)
        .ok_or(Error::Corrupt("version index and authority disagree"))
}

struct PageBuild<T, C> {
    cut: Cut,
    limits: PageLimits,
    items: Vec<T>,
    bytes: usize,
    decoded_bytes: usize,
    examined: usize,
    resume: Option<C>,
}

impl<T, C> PageBuild<T, C> {
    fn new(cut: Cut, limits: PageLimits, resume: Option<C>) -> Self {
        Self {
            cut,
            limits,
            items: Vec::new(),
            bytes: 0,
            decoded_bytes: 0,
            examined: 0,
            resume,
        }
    }

    fn visit(&mut self) -> bool {
        let allowed = self.items.len() < self.limits.rows && self.examined < self.limits.examined;
        self.examined += usize::from(allowed);
        allowed
    }

    fn charge_decode(&mut self, bytes: usize) -> bool {
        if bytes > MAX_PAGE_DECODED_BYTES - self.decoded_bytes {
            return false;
        }
        self.decoded_bytes += bytes;
        true
    }

    fn can_return(&self, bytes: usize) -> Result<bool> {
        if self.items.is_empty() && bytes > self.limits.bytes {
            return Err(Error::Limit("first result exceeds page byte budget"));
        }
        Ok(bytes <= self.limits.bytes - self.bytes)
    }

    fn push(&mut self, item: T, bytes: usize, cursor: C) {
        self.items.push(item);
        self.bytes += bytes;
        self.resume = Some(cursor);
    }

    fn finish(self, more: bool) -> Page<T, C> {
        Page {
            cut: self.cut,
            items: self.items,
            examined: self.examined,
            decoded_bytes: self.decoded_bytes,
            next: if more { self.resume } else { None },
        }
    }
}

#[cfg(test)]
mod tests;
