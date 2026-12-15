//! Each range ends with cumulative frame offsets and a checksummed directory.
use crate::{Error, Result, StoreId, frame};
use sha2::{Digest, Sha256};
use std::ops::Range;

pub(super) const MAGIC: &[u8; 4] = b"QPR1";
pub(crate) const MAX_ROWS: usize = 256;
pub(super) const TARGET_BYTES: usize = 64 * 1024;
const PREFIX: usize = 4 + 16 + 3 * 8;
const HASH: usize = 32;
const FIXED: usize = PREFIX + 4 + HASH;

pub(super) fn directory_len(rows: usize) -> usize {
    FIXED + 4 * rows
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(super) struct Prefix {
    pub id: StoreId,
    pub through: u64,
    pub partitions: u64,
    pub bytes: u64,
}

fn verify(bytes: &[u8]) -> Result<()> {
    let (data, checksum) = bytes.split_at(bytes.len() - HASH);
    if Sha256::digest(data).as_slice() != checksum {
        return Err(Error::Corrupt("partition directory checksum mismatch"));
    }
    Ok(())
}

impl Prefix {
    pub fn empty(id: StoreId) -> Self {
        Self {
            id,
            through: 0,
            partitions: 0,
            bytes: 0,
        }
    }

    fn append(self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&self.id.0);
        for n in [self.through, self.partitions, self.bytes] {
            buf.extend_from_slice(&n.to_be_bytes());
        }
    }

    pub fn encode(self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(PREFIX + HASH);
        self.append(&mut buf);
        buf.extend_from_slice(&Sha256::digest(&buf));
        buf
    }

    pub fn decode(buf: &[u8]) -> Result<Self> {
        if buf.len() != PREFIX + HASH {
            return Err(Error::Corrupt("invalid partition marker size"));
        }
        verify(buf)?;
        Self::parse(&buf[..PREFIX])
    }

    fn parse(buf: &[u8]) -> Result<Self> {
        if !buf.starts_with(MAGIC) {
            return Err(Error::Corrupt("invalid partition format"));
        }
        let number = |i| u64::from_be_bytes(buf[i..i + 8].try_into().expect("fixed prefix"));
        let p = Self {
            id: StoreId(buf[4..20].try_into().expect("fixed prefix")),
            through: number(20),
            partitions: number(28),
            bytes: number(36),
        };
        if p.partitions == 0
            || p.partitions > p.through
            || p.through.div_ceil(MAX_ROWS as u64) > p.partitions
            || p.bytes < p.through
        {
            return Err(Error::Corrupt("invalid partition counts"));
        }
        Ok(p)
    }

    pub fn directory_bytes(self) -> Result<u64> {
        self.partitions
            .checked_mul(FIXED as u64)
            .and_then(|n| n.checked_add(self.through.checked_mul(4)?))
            .ok_or(Error::Corrupt("partition directory size overflow"))
    }

    pub fn seal(self, buf: &mut Vec<u8>, offsets: &[u32]) -> Result<Self> {
        let begin = buf.len();
        let prefix = Self {
            id: self.id,
            through: self.through + offsets.len() as u64,
            partitions: self.partitions + 1,
            bytes: self
                .bytes
                .checked_add(begin as u64)
                .ok_or(Error::Corrupt("partition bytes overflow"))?,
        };
        for offset in offsets {
            buf.extend_from_slice(&offset.to_be_bytes());
        }
        prefix.append(buf);
        buf.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
        buf.extend_from_slice(&Sha256::digest(&buf[begin..]));
        Ok(prefix)
    }
}

pub(super) struct Directory<'a> {
    pub prefix: Prefix,
    pub first: u64,
    offsets: &'a [[u8; 4]],
}

impl<'a> Directory<'a> {
    pub fn read(raw: &'a [u8], key: u64, marker: Prefix) -> Result<Self> {
        if raw.len() < FIXED + 4 {
            return Err(Error::Corrupt("truncated partition"));
        }
        let tag = raw.len() - FIXED;
        let n = u32::from_be_bytes(
            raw[tag + PREFIX..raw.len() - HASH]
                .try_into()
                .expect("count"),
        ) as usize;
        if !(1..=MAX_ROWS).contains(&n) || tag < n * 4 || key < n as u64 {
            return Err(Error::Corrupt("invalid partition width"));
        }
        let size = tag - n * 4;
        verify(&raw[size..])?;
        let prefix = Prefix::parse(&raw[tag..tag + PREFIX])?;
        let first = key - n as u64 + 1;
        if prefix.id != marker.id
            || prefix.through != key
            || key > marker.through
            || prefix.partitions > marker.partitions
            || prefix.bytes > marker.bytes
            || (key == marker.through && prefix != marker)
            || (key < marker.through
                && (prefix.partitions == marker.partitions || prefix.bytes == marker.bytes))
            || (first == 1) != (prefix.partitions == 1)
            || (first == 1 && size as u64 != prefix.bytes)
            || (n > 1 && size > TARGET_BYTES)
        {
            return Err(Error::Corrupt("partition does not match route"));
        }
        let offsets = raw[size..tag].as_chunks::<4>().0;
        let mut start = 0;
        for offset in offsets {
            let end = u32::from_be_bytes(*offset) as usize;
            if end <= start || end - start > frame::MAX_STORED_BYTES || end > size {
                return Err(Error::Corrupt("invalid partition frame boundaries"));
            }
            start = end;
        }
        if start != size {
            return Err(Error::Corrupt("unaccounted partition bytes"));
        }
        Ok(Self {
            prefix,
            first,
            offsets,
        })
    }

    pub fn span(&self, seq: u64) -> Result<Range<usize>> {
        if !(self.first..=self.prefix.through).contains(&seq) {
            return Err(Error::Corrupt("gap between partitions"));
        }
        let i = (seq - self.first) as usize;
        let end = |j: usize| u32::from_be_bytes(self.offsets[j]) as usize;
        Ok(if i == 0 { 0 } else { end(i - 1) }..end(i))
    }
}
