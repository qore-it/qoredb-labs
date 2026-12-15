//! A sealed prefix of main history and an append-only tail share one snapshot.
mod batch;
mod external;
mod format;
mod routes;
#[cfg(test)]
mod tests;

use crate::error::StorageResult;
use crate::schema::{self, FRAMES, LAYOUT_KEY, METADATA, TWO_UNIT_LAYOUT};
use crate::tier::{Locator, Tier};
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
pub(crate) use external::{Transfer, hydrate};
pub(crate) use format::MAX_ROWS;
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

pub(crate) fn inspect(
    read: &ReadTransaction,
    info: StoreInfo,
    tier: Option<&Tier>,
) -> Result<PartitionInfo> {
    coverage(read, info, tier, true)
}

fn coverage(
    read: &ReadTransaction,
    info: StoreInfo,
    tier: Option<&Tier>,
    check_routes: bool,
) -> Result<PartitionInfo> {
    let frames = Frames::open(read, tier)?;
    let p = if let Some((routes, packs)) = &frames.cold {
        let p = routes.sealed;
        if p.id != info.store_id
            || p.through > info.head
            || p.bytes > info.stored_frame_bytes
            || (p.through == info.head) != (p.bytes == info.stored_frame_bytes)
            || packs.len().storage()? != p.partitions
        {
            return Err(Error::Corrupt("inconsistent partition coverage"));
        }
        if check_routes {
            frames.get(1)?;
            if let Some(external) = routes.external {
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
    cold: Option<(Routes, Table)>,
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

impl Frames {
    pub fn open(read: &ReadTransaction, tier: Option<&Tier>) -> Result<Self> {
        let prefix = marker(&read.open_table(METADATA).storage()?)?;
        if prefix.is_some_and(|p| p.external.is_some()) && tier.is_none() {
            return Err(Error::Invalid("external history requires --tier-dir DIR"));
        }
        let cold = match prefix {
            Some(p) => Some((p, read.open_table(PACKS).storage()?)),
            None => None,
        };
        Ok(Self {
            hot: read.open_table(FRAMES).storage()?,
            cold,
            tier: tier.cloned(),
            last: RefCell::default(),
        })
    }

    fn resolve(
        &self,
        routes: Routes,
        key: u64,
        value: AccessGuard<'static, &'static [u8]>,
    ) -> Result<Raw> {
        if !routes.external.is_some_and(|p| key <= p.through) {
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
        let bytes: Arc<[u8]> = tier.read(Locator::decode(value.value())?)?.into();
        self.last.replace(Some((key, bytes.clone())));
        Ok(Raw::External(bytes))
    }

    pub fn get(&self, seq: u64) -> Result<Stored> {
        if let Some((routes, packs)) = &self.cold
            && seq <= routes.sealed.through
        {
            let (key, raw) = packs
                .range(seq..)
                .storage()?
                .next()
                .transpose()
                .storage()?
                .ok_or(Error::Corrupt("missing partition"))?;
            let raw = self.resolve(*routes, key.value(), raw)?;
            let directory = routes.directory(key.value(), raw.value())?;
            let span = directory.span(seq)?;
            return Ok(Stored { raw, span });
        }
        let raw = self
            .hot
            .get(seq)
            .storage()?
            .ok_or(Error::Corrupt("indexed transaction missing"))?;
        Ok(Stored {
            span: 0..raw.value().len(),
            raw: Raw::Inline(raw),
        })
    }

    pub fn audit(&self, after: u64, end: u64) -> Result<()> {
        let Some((routes, packs)) = &self.cold else {
            return Ok(());
        };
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
                let bytes = self.resolve(*routes, key.value(), raw)?;
                routes.directory(key.value(), bytes.value())?.prefix
            }
        };
        for row in packs.range(after + 1..).storage()? {
            let (key, raw) = row.storage()?;
            let raw = self.resolve(*routes, key.value(), raw)?;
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
