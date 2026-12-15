//! A sealed prefix of main history and an append-only tail share one snapshot.
mod batch;
mod code;
mod external;
mod format;
mod pool;
mod proof;
mod renewal;
mod routes;
#[cfg(test)]
mod tests;

use crate::error::StorageResult;
use crate::schema::{self, FRAMES, LAYOUT_KEY, METADATA, TWO_UNIT_LAYOUT};
use crate::tier::{CacheKey, Locator, ProofCache, Tier};
use crate::{Error, Result, Store, StoreId, StoreInfo};
use format::{Directory, Prefix};
use redb::{
    AccessGuard, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, TableDefinition,
};
use routes::{Routes, marker};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::{cell::RefCell, sync::Arc};

pub(crate) use batch::Batch;
pub use code::CodeRepairReport;
pub(crate) use external::{Backfill, Transfer, hydrate};
pub(crate) use format::MAX_ROWS;
pub use pool::{BalancedRepairReport, PoolRepairReport};
pub use proof::FrameIndexInfo;
pub(crate) use renewal::MirrorCursor;
pub use renewal::TierRepairReport;
pub use routes::TierInfo;
pub(crate) use routes::tier_info;

const PACKS: TableDefinition<u64, &[u8]> = TableDefinition::new("qoredb.partition.v1");
type Table = ReadOnlyTable<u64, &'static [u8]>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PartitionInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub through: u64,
    pub partitions: u64,
    pub hot_rows: u64,
    pub stored_frame_bytes: u64,
    pub packed_frame_bytes: u64,
    pub directory_bytes: u64,
}

impl Store {
    pub fn packed_layout(&self) -> Result<bool> {
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            Ok(marker(&read.open_table(METADATA).storage()?)?.is_some_and(|r| r.packed))
        })
    }

    pub fn compact_layout(&self) -> Result<bool> {
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            Ok(marker(&read.open_table(METADATA).storage()?)?.is_some_and(|r| r.compact))
        })
    }

    /// Physical coverage of ordinary main frames, independent of any server policy.
    pub fn partitions(&self) -> Result<PartitionInfo> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "partitioning requires an ordinary store",
            ));
        }
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            coverage(&read, schema::read_info(&read)?, self.tier.as_ref(), false)
        })
    }

    pub fn tier(&self) -> Result<TierInfo> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("tier requires an ordinary store"));
        }
        self.observe(|| tier_info(&*self.db))
    }
}

pub(crate) fn coverage(
    read: &ReadTransaction,
    info: StoreInfo,
    tier: Option<&Tier>,
    check_routes: bool,
) -> Result<PartitionInfo> {
    let frames = Frames::open(read, tier)?;
    let p = if let Some(cold) = &frames.cold {
        let p = cold.routes.sealed;
        if p.id != info.store_id
            || p.through > info.head
            || p.bytes > info.stored_frame_bytes
            || (p.through == info.head) != (p.bytes == info.stored_frame_bytes)
            || cold.packs.len().storage()? != p.partitions
        {
            return Err(Error::Corrupt("inconsistent partition coverage"));
        }
        if check_routes {
            frames.get(1)?;
            if let Some(indexed) = cold.routes.indexed {
                frames.get(indexed.through)?;
            }
            if let Some(external) = cold.routes.external {
                frames.get(external.through)?;
            }
            frames.get(p.through)?;
        }
        p
    } else {
        Prefix::empty(info.store_id)
    };
    let hot_rows = info.head - p.through;
    if frames.hot.len().storage()? != hot_rows
        || frames.hot.first().storage()?.map(|r| r.0.value())
            != (hot_rows > 0).then(|| p.through + 1)
        || frames.hot.last().storage()?.map(|r| r.0.value()) != (hot_rows > 0).then_some(info.head)
    {
        return Err(Error::Corrupt("authority tail does not match metadata"));
    }
    Ok(PartitionInfo {
        store_id: info.store_id,
        head: info.head,
        through: p.through,
        partitions: p.partitions,
        hot_rows,
        stored_frame_bytes: info.stored_frame_bytes,
        packed_frame_bytes: p.bytes,
        directory_bytes: p.directory_bytes()?,
    })
}

pub(crate) struct Frames {
    hot: Table,
    cold: Option<Box<Sealed>>,
}

struct Sealed {
    routes: Routes,
    packs: Table,
    tier: Option<Tier>,
    last: RefCell<Option<(u64, Arc<[u8]>)>>,
}

enum Raw {
    Inline(AccessGuard<'static, &'static [u8]>),
    External(Arc<[u8]>),
}

impl Raw {
    fn value(&self) -> &[u8] {
        match self {
            Self::Inline(value) => value.value(),
            Self::External(value) => value,
        }
    }
}

pub(crate) struct Stored {
    raw: Raw,
    span: Range<usize>,
}

impl Stored {
    pub fn value(&self) -> &[u8] {
        &self.raw.value()[self.span.clone()]
    }
}

impl AsRef<[u8]> for Stored {
    fn as_ref(&self) -> &[u8] {
        self.value()
    }
}

fn check_codec(stored: &[u8], routes: Option<&Routes>) -> Result<()> {
    if !routes.is_some_and(|r| r.packed) && crate::frame::is_packed(stored) {
        return Err(Error::Corrupt("packed frame outside a marked range"));
    }
    if !routes.is_some_and(|r| r.compact) && crate::frame::is_compact(stored) {
        return Err(Error::Corrupt("compact frame outside a marked range"));
    }
    Ok(())
}

impl Frames {
    pub fn open(read: &ReadTransaction, tier: Option<&Tier>) -> Result<Self> {
        let prefix = marker(&read.open_table(METADATA).storage()?)?;
        if prefix.is_some_and(|p| p.external.is_some()) && tier.is_none() {
            return Err(Error::Invalid("external history requires --tier-dir DIR"));
        }
        let cold = match prefix {
            Some(routes) => Some(Box::new(Sealed {
                routes,
                packs: read.open_table(PACKS).storage()?,
                tier: tier.cloned(),
                last: RefCell::default(),
            })),
            None => None,
        };
        Ok(Self {
            hot: read.open_table(FRAMES).storage()?,
            cold,
        })
    }

    pub fn get(&self, seq: u64) -> Result<Stored> {
        self.lookup(seq, false)
    }

    pub fn sparse(&self, seq: u64) -> Result<Stored> {
        self.lookup(seq, true)
    }

    fn lookup(&self, seq: u64, sparse: bool) -> Result<Stored> {
        if let Some(cold) = &self.cold
            && seq <= cold.routes.sealed.through
        {
            return cold.lookup(seq, sparse);
        }
        let raw = self
            .hot
            .get(seq)
            .storage()?
            .ok_or(Error::Corrupt("indexed transaction missing"))?;
        check_codec(raw.value(), None)?;
        Ok(Stored {
            span: 0..raw.value().len(),
            raw: Raw::Inline(raw),
        })
    }

    pub fn audit(&self, after: u64, end: u64) -> Result<()> {
        if let Some(cold) = &self.cold {
            cold.audit(after, end)?;
        }
        Ok(())
    }
}

impl Sealed {
    fn has_loaded(&self, key: u64) -> bool {
        self.last
            .borrow()
            .as_ref()
            .is_some_and(|(cached, _)| *cached == key)
    }

    fn adaptive(
        &self,
        tier: &Tier,
        cache: &ProofCache,
        key: u64,
        seq: u64,
        record: &[u8],
    ) -> Result<Stored> {
        let loc = Locator::decode(record)?;
        let id = self.routes.sealed.id;
        let index = CacheKey(id.0, key, loc);
        if let Some(proof) = cache.find(index) {
            let entry = proof::Entry::cached(id, key, loc, &proof)?;
            let frame = entry.point(tier, seq)?;
            cache.hit(index, &proof, frame.len());
            return Ok(Stored {
                span: 0..frame.len(),
                raw: Raw::External(frame.into()),
            });
        }
        let bytes: Arc<[u8]> = tier.read(loc)?.into();
        let dir = self.routes.directory(key, &bytes)?;
        let span = dir.span(seq)?;
        let rows = (key - dir.first + 1) as usize;
        cache.learn(index, rows, proof::record_bytes(rows), || {
            proof::build(loc, &bytes, &dir)
        })?;
        self.last.replace(Some((key, bytes.clone())));
        Ok(Stored {
            raw: Raw::External(bytes),
            span,
        })
    }

    fn resolve(&self, key: u64, value: AccessGuard<'static, &'static [u8]>) -> Result<Raw> {
        if self.routes.external.is_none_or(|p| key > p.through) {
            return Ok(Raw::Inline(value));
        }
        if let Some((cached, bytes)) = &*self.last.borrow()
            && *cached == key
        {
            return Ok(Raw::External(bytes.clone()));
        }
        let tier = self
            .tier
            .as_ref()
            .ok_or(Error::Corrupt("missing tier binding"))?;
        let entry = proof::Entry::parse(&self.routes, key, value.value())?;
        let bytes: Arc<[u8]> = tier.read(entry.loc)?.into();
        if self.routes.indexed.is_some_and(|p| key <= p.through) {
            entry.verify_full(&bytes, &self.routes.directory(key, &bytes)?)?;
        }
        self.last.replace(Some((key, bytes.clone())));
        Ok(Raw::External(bytes))
    }

    fn lookup(&self, seq: u64, sparse: bool) -> Result<Stored> {
        let (key, raw) = self
            .packs
            .range(seq..)
            .storage()?
            .next()
            .transpose()
            .storage()?
            .ok_or(Error::Corrupt("missing partition"))?;
        let key = key.value();
        let stored = self.load(key, raw, seq, sparse)?;
        check_codec(stored.value(), Some(&self.routes))?;
        if self.routes.packed
            && let Some(bytes) =
                crate::frame::resolve(stored.value(), self.routes.sealed.id, seq, |prior| {
                    let record = self
                        .packs
                        .get(key)
                        .storage()?
                        .ok_or(Error::Corrupt("missing anchor range"))?;
                    self.load(key, record, prior, sparse)
                })?
        {
            return Ok(Stored {
                span: 0..bytes.len(),
                raw: Raw::External(bytes.into()),
            });
        }
        Ok(stored)
    }

    fn load(
        &self,
        key: u64,
        raw: AccessGuard<'static, &'static [u8]>,
        seq: u64,
        sparse: bool,
    ) -> Result<Stored> {
        let routes = &self.routes;
        if sparse
            && let Some(external) = routes.external
            && seq <= external.through
            && let Some(tier) = &self.tier
            && tier.mode() != crate::TierReadMode::Whole
        {
            if let Some(indexed) = routes.indexed
                && seq <= indexed.through
            {
                if key > indexed.through {
                    return Err(Error::Corrupt("missing tier frame route"));
                }
                let entry = proof::Entry::parse(routes, key, raw.value())?;
                let frame = entry.point(tier, seq)?;
                return Ok(Stored {
                    span: 0..frame.len(),
                    raw: Raw::External(frame.into()),
                });
            }
            if key > external.through {
                return Err(Error::Corrupt("missing external tier route"));
            }
            if let Some(cache) = tier.cache()
                && !self.has_loaded(key)
            {
                return self.adaptive(tier, cache, key, seq, raw.value());
            }
        }
        let raw = self.resolve(key, raw)?;
        let directory = routes.directory(key, raw.value())?;
        let span = directory.span(seq)?;
        Ok(Stored { raw, span })
    }

    fn audit(&self, after: u64, end: u64) -> Result<()> {
        let routes = &self.routes;
        let packs = &self.packs;
        let end = end.min(routes.sealed.through);
        if after >= end {
            return Ok(());
        }
        let mut previous = match packs
            .range(..=after)
            .storage()?
            .next_back()
            .transpose()
            .storage()?
        {
            None => Prefix::empty(routes.sealed.id),
            Some((key, raw)) => {
                let bytes = self.resolve(key.value(), raw)?;
                routes.directory(key.value(), bytes.value())?.prefix
            }
        };
        for row in packs.range(after + 1..).storage()? {
            let (key, raw) = row.storage()?;
            let raw = self.resolve(key.value(), raw)?;
            let directory = routes.directory(key.value(), raw.value())?;
            let current = directory.prefix;
            let bytes = directory.span(current.through)?.end as u64;
            if previous.through + 1 != directory.first
                || previous.partitions + 1 != current.partitions
                || current.bytes.checked_sub(previous.bytes) != Some(bytes)
            {
                return Err(Error::Corrupt("partition chain mismatch"));
            }
            if current.through >= end {
                return Ok(());
            }
            previous = current;
        }
        Err(Error::Corrupt("incomplete partition chain"))
    }
}
