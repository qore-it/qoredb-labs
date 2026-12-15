//! A sealed prefix of main history and an append-only tail share one snapshot.
mod batch;
mod format;
#[cfg(test)]
mod tests;

use crate::error::StorageResult;
use crate::schema::{self, FRAMES, LAYOUT_KEY, METADATA, TWO_UNIT_LAYOUT};
use crate::{Error, Result, Store, StoreId, StoreInfo};
use format::{Directory, MAGIC, Prefix};
use redb::{
    AccessGuard, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable,
    ReadableTableMetadata, TableDefinition,
};
use serde::{Deserialize, Serialize};
use std::ops::Range;

pub(crate) use batch::Batch;
pub(crate) use format::MAX_ROWS;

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
            inspect(&read, schema::read_info(&read)?)
        })
    }
}

fn marker(meta: &impl ReadableTable<u8, &'static [u8]>) -> Result<Option<Prefix>> {
    match meta.get(LAYOUT_KEY).storage()?.as_ref().map(|v| v.value()) {
        None | Some(TWO_UNIT_LAYOUT) => Ok(None),
        Some(value) if value.starts_with(MAGIC) => Prefix::decode(value).map(Some),
        _ => Err(Error::Unsupported("unknown frame layout")),
    }
}

pub(crate) fn inspect(read: &ReadTransaction, info: StoreInfo) -> Result<PartitionInfo> {
    let frames = Frames::open(read)?;
    let p = if let Some((p, packs)) = &frames.cold {
        if p.id != info.store_id
            || p.through > info.head
            || p.bytes > info.stored_frame_bytes
            || (p.through == info.head) != (p.bytes == info.stored_frame_bytes)
            || packs.len().storage()? != p.partitions
        {
            return Err(Error::Corrupt("inconsistent partition coverage"));
        }
        frames.get(1)?;
        frames.get(p.through)?;
        *p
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
    cold: Option<(Prefix, Table)>,
}

pub(crate) struct Stored {
    raw: AccessGuard<'static, &'static [u8]>,
    span: Range<usize>,
}

impl Stored {
    pub fn value(&self) -> &[u8] {
        &self.raw.value()[self.span.clone()]
    }
}

impl Frames {
    pub fn open(read: &ReadTransaction) -> Result<Self> {
        let prefix = marker(&read.open_table(METADATA).storage()?)?;
        let cold = match prefix {
            Some(p) => Some((p, read.open_table(PACKS).storage()?)),
            None => None,
        };
        Ok(Self {
            hot: read.open_table(FRAMES).storage()?,
            cold,
        })
    }

    pub fn get(&self, seq: u64) -> Result<Stored> {
        if let Some((prefix, packs)) = &self.cold
            && seq <= prefix.through
        {
            let (key, raw) = packs
                .range(seq..)
                .storage()?
                .next()
                .transpose()
                .storage()?
                .ok_or(Error::Corrupt("missing partition"))?;
            let directory = Directory::read(raw.value(), key.value(), *prefix)?;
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
            raw,
        })
    }

    pub fn audit(&self, after: u64, end: u64) -> Result<()> {
        let Some((marker, packs)) = &self.cold else {
            return Ok(());
        };
        let end = end.min(marker.through);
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
            None => Prefix::empty(marker.id),
            Some((key, raw)) => Directory::read(raw.value(), key.value(), *marker)?.prefix,
        };
        for row in packs.range(after + 1..).storage()? {
            let (key, raw) = row.storage()?;
            let directory = Directory::read(raw.value(), key.value(), *marker)?;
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
