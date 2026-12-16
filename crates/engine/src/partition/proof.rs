//! A trusted catalog entry binds every selected span to the original range.
use super::*;
use crate::frame;
use crate::tier::{ExtentSpan, LOCATOR_BYTES, REFERENCE_BYTES};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 4] = b"QFP1";
const EXTENT: &[u8; 4] = b"QFE1";
const HEADER: usize = 8;
const STRIDE: usize = 36;
const HASH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameIndexInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub through: u64,
    pub ranges: u64,
    pub proof_bytes: u64,
}

impl Store {
    pub fn frame_index(&self) -> Result<FrameIndexInfo> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("frame index requires an ordinary store"));
        }
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            let routes = marker(&read.open_table(METADATA).storage()?)?;
            let empty = Prefix::empty(info.store_id);
            let p = routes.and_then(|r| r.external).unwrap_or(empty);
            let indexed = routes.and_then(|r| r.indexed).unwrap_or(empty);
            if p.id != info.store_id || p.through > info.head || p.bytes > info.stored_frame_bytes {
                return Err(Error::Corrupt("frame proof coverage exceeds authority"));
            }
            let proof_bytes = indexed
                .partitions
                .checked_mul((HEADER + HASH) as u64)
                .and_then(|n| n.checked_add(indexed.through.checked_mul(STRIDE as u64)?))
                .ok_or(Error::Corrupt("frame proof byte count overflow"))?;
            Ok(FrameIndexInfo {
                store_id: info.store_id,
                head: info.head,
                external_through: p.through,
                external_ranges: p.partitions,
                through: indexed.through,
                ranges: indexed.partitions,
                proof_bytes,
            })
        })
    }
}

fn checksum(store: StoreId, key: u64, record: &[u8]) -> [u8; HASH] {
    let mut hash = Sha256::new();
    hash.update(b"qoredb/tier-proof/v1");
    hash.update(store.0);
    hash.update(key.to_be_bytes());
    hash.update(record);
    hash.finalize().into()
}

pub(super) fn record_bytes(rows: usize) -> usize {
    LOCATOR_BYTES + HEADER + rows * STRIDE + HASH
}

pub(super) fn build(loc: Locator, raw: &[u8], dir: &Directory<'_>) -> Result<Vec<u8>> {
    let p = dir.prefix;
    let width = (p.through - dir.first + 1) as u32;
    let mut result = Vec::with_capacity(record_bytes(width as usize));
    result.extend_from_slice(&loc.encode());
    result.extend_from_slice(if loc.extent.is_some() { EXTENT } else { MAGIC });
    result.extend_from_slice(&width.to_be_bytes());
    for seq in dir.first..=p.through {
        let span = dir.span(seq)?;
        result.extend_from_slice(&(span.end as u32).to_be_bytes());
        result.extend_from_slice(&Sha256::digest(&raw[span]));
    }
    if let Some(span) = loc.extent {
        result.extend_from_slice(&span.encode());
    }
    result.extend_from_slice(&checksum(p.id, p.through, &result));
    Ok(result)
}

struct Proof<'a> {
    first: u64,
    rows: &'a [[u8; STRIDE]],
}

impl<'a> Proof<'a> {
    fn checked(record: &'a [u8], id: StoreId, end: u64, loc: Locator) -> Result<Self> {
        let data = &record[LOCATOR_BYTES..];
        let (tag, extra) = if loc.extent.is_some() {
            (EXTENT, REFERENCE_BYTES)
        } else {
            (MAGIC, 0)
        };
        if data.len() < HEADER + HASH || !data.starts_with(tag) {
            return Err(Error::Corrupt("missing tier frame proof"));
        }
        let n = u32::from_be_bytes(data[4..8].try_into().expect("proof header")) as usize;
        if !(1..=MAX_ROWS).contains(&n)
            || n as u64 > end
            || data.len() != HEADER + n * STRIDE + extra + HASH
        {
            return Err(Error::Corrupt("invalid tier proof width"));
        }
        let (body, digest) = record.split_at(record.len() - HASH);
        if checksum(id, end, body) != digest {
            return Err(Error::Corrupt("tier proof binding mismatch"));
        }
        let rows = data[HEADER..HEADER + n * STRIDE].as_chunks::<STRIDE>().0;
        let mut start = 0;
        for row in rows {
            let next = offset(row);
            if next <= start || next - start > frame::MAX_STORED_BYTES || next > loc.len() {
                return Err(Error::Corrupt("invalid tier proof span"));
            }
            start = next;
        }
        if start + format::directory_len(n) != loc.len() || (n > 1 && start > format::TARGET_BYTES)
        {
            return Err(Error::Corrupt("tier proof length mismatch"));
        }
        Ok(Self {
            first: end - n as u64 + 1,
            rows,
        })
    }

    fn span(&self, seq: u64) -> Result<(Range<usize>, &[u8])> {
        let i = seq
            .checked_sub(self.first)
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < self.rows.len())
            .ok_or(Error::Corrupt("gap in tier proof"))?;
        let start = if i == 0 { 0 } else { offset(&self.rows[i - 1]) };
        let row = &self.rows[i];
        Ok((start..offset(row), &row[4..]))
    }
}

fn offset(row: &[u8; STRIDE]) -> usize {
    u32::from_be_bytes(row[..4].try_into().expect("fixed offset")) as usize
}

pub(super) struct Entry<'a> {
    pub loc: Locator,
    proof: Option<Proof<'a>>,
}

impl<'a> Entry<'a> {
    pub fn cached(id: StoreId, key: u64, loc: Locator, record: &'a [u8]) -> Result<Self> {
        if !record.starts_with(&loc.encode()) {
            return Err(Error::Corrupt("cached proof has a different tier locator"));
        }
        let proof = Some(Proof::checked(record, id, key, loc)?);
        Ok(Self { loc, proof })
    }

    pub fn parse(routes: &Routes, key: u64, record: &'a [u8]) -> Result<Self> {
        if routes.external.is_none_or(|p| key > p.through) {
            return Err(Error::Corrupt("locator outside external prefix"));
        }
        let base = record
            .get(..LOCATOR_BYTES)
            .ok_or(Error::Corrupt("truncated tier locator"))?;
        let mut loc = Locator::decode(base)?;
        if let Some(c) = routes.extent {
            let at = record
                .len()
                .checked_sub(REFERENCE_BYTES + HASH)
                .ok_or(Error::Corrupt("truncated extent record"))?;
            loc.extent = Some(ExtentSpan::decode(
                &record[at..at + REFERENCE_BYTES],
                c.width,
                key,
                loc.len(),
            )?);
        }
        routes.check_locator(key, loc)?;
        let proof = if routes.indexed.is_some_and(|p| key <= p.through) {
            Some(Proof::checked(record, routes.sealed.id, key, loc)?)
        } else {
            if record.len() != LOCATOR_BYTES {
                return Err(Error::Corrupt("untracked tier proof"));
            }
            None
        };
        if let Some(span) = loc.extent {
            let first = proof
                .as_ref()
                .ok_or(Error::Corrupt("extent without proof"))?
                .first;
            if (span.index == 0 && first != span.after + 1)
                || (span.index > 0 && first <= span.after + 1)
            {
                return Err(Error::Corrupt("extent proof endpoint mismatch"));
            }
        }
        Ok(Self { loc, proof })
    }

    pub fn point(
        &self,
        tier: &Tier,
        seq: u64,
        source: crate::tier::ProofSource,
        anchor: bool,
    ) -> Result<Vec<u8>> {
        let proof = self
            .proof
            .as_ref()
            .ok_or(Error::Corrupt("missing tier frame proof"))?;
        let (span, digest) = proof.span(seq)?;
        tier.read_frame(
            self.loc,
            span,
            digest,
            crate::tier::ProofUse {
                source,
                anchor,
                bytes: (record_bytes(proof.rows.len())
                    + usize::from(self.loc.extent.is_some()) * REFERENCE_BYTES)
                    as u64,
            },
        )
    }

    pub fn verify_full(&self, raw: &[u8], dir: &Directory<'_>) -> Result<()> {
        if let Some((crate::CodePlacement::Cycle, bucket)) = self.loc.route
            && u64::from(bucket) != (dir.prefix.partitions - 1) % 8
        {
            return Err(Error::Corrupt("cycle bucket does not match range ordinal"));
        }
        if let Some(index) = &self.proof {
            if index.first != dir.first {
                return Err(Error::Corrupt("tier proof start differs from object"));
            }
            for seq in dir.first..=dir.prefix.through {
                let (span, digest) = index.span(seq)?;
                if span != dir.span(seq)? || Sha256::digest(&raw[span]).as_slice() != digest {
                    return Err(Error::Corrupt("tier proof differs from verified object"));
                }
            }
        }
        Ok(())
    }
}
