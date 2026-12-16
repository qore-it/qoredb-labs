use super::*;
use crate::tier::LOCATOR_BYTES;
use sha2::{Digest, Sha256};

const EXTERNAL: &[u8; 4] = b"QPX1";
const INDEXED: &[u8; 4] = b"QPX2";
const COMPACT: &[u8; 4] = b"QPC1";
const PACKED: &[u8; 4] = b"QPZ1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Routes {
    pub compact: bool,
    pub packed: bool,
    pub sealed: Prefix,
    pub external: Option<Prefix>,
    pub indexed: Option<Prefix>,
    pub placement: Option<placement::Placement>,
    pub extent: Option<extent::Census>,
}

impl Routes {
    pub fn encode(self) -> Vec<u8> {
        let inner = self.encode_inner();
        let inner = if let Some(p) = self.placement {
            p.wrap(inner)
        } else {
            inner
        };
        if let Some(c) = self.extent {
            c.wrap(inner)
        } else {
            inner
        }
    }

    fn encode_inner(self) -> Vec<u8> {
        let inner = match (self.external, self.indexed) {
            (None, None) => self.sealed.encode(),
            (Some(p), None) => [EXTERNAL.as_slice(), &self.sealed.encode(), &p.encode()].concat(),
            (Some(p), Some(i)) => [
                INDEXED.as_slice(),
                &self.sealed.encode(),
                &p.encode(),
                &i.encode(),
            ]
            .concat(),
            (None, Some(_)) => unreachable!("proofs require external ranges"),
        };
        if !self.compact && !self.packed {
            return inner;
        }
        let tag = if self.packed { PACKED } else { COMPACT };
        let mut marked = [tag.as_slice(), inner.as_slice()].concat();
        marked.extend_from_slice(&Sha256::digest(&marked));
        marked
    }

    pub fn directory<'a>(&self, key: u64, raw: &'a [u8]) -> Result<Directory<'a>> {
        let mut prior = None;
        for p in [self.indexed, self.external, Some(self.sealed)]
            .into_iter()
            .flatten()
        {
            if key <= p.through {
                let d = Directory::read(raw, key, p)?;
                if prior.is_some_and(|e: Prefix| {
                    d.first <= e.through
                        || d.prefix.partitions <= e.partitions
                        || d.prefix.bytes <= e.bytes
                }) {
                    return Err(Error::Corrupt("range crosses tier boundary"));
                }
                return Ok(d);
            }
            prior = Some(p);
        }
        Err(Error::Corrupt("range past sealed prefix"))
    }
}

pub(super) fn marker(meta: &impl ReadableTable<u8, &'static [u8]>) -> Result<Option<Routes>> {
    let Some(value) = meta.get(LAYOUT_KEY).storage()? else {
        return Ok(None);
    };
    let mut raw = value.value();
    if raw == TWO_UNIT_LAYOUT {
        return Ok(None);
    }
    let (extent, inner) = extent::Census::split(raw)?;
    let (placement, inner) = placement::Placement::split(inner)?;
    raw = inner;
    let packed = raw.starts_with(PACKED);
    let compact = packed || raw.starts_with(COMPACT);
    if compact {
        if !matches!(raw.len(), 112 | 192 | 268) {
            return Err(Error::Corrupt("invalid compact route length"));
        }
        let (body, check) = raw.split_at(raw.len() - 32);
        if Sha256::digest(body).as_slice() != check {
            return Err(Error::Corrupt("compact route checksum mismatch"));
        }
        raw = &body[4..];
    }
    if raw.starts_with(format::MAGIC) {
        if placement.is_some() || extent.is_some() {
            return Err(Error::Corrupt("placement without external history"));
        }
        return Ok(Some(Routes {
            compact,
            packed,
            sealed: Prefix::decode(raw)?,
            external: None,
            indexed: None,
            placement,
            extent,
        }));
    }
    let (data, indexed) = if let Some(data) = raw.strip_prefix(INDEXED) {
        if data.len() != 228 {
            return Err(Error::Corrupt("invalid frame proof marker size"));
        }
        (&data[..152], Some(Prefix::decode(&data[152..])?))
    } else if let Some(data) = raw.strip_prefix(EXTERNAL) {
        if data.len() != 152 {
            return Err(Error::Corrupt("invalid tier marker size"));
        }
        (data, None)
    } else {
        return Err(Error::Unsupported("unknown frame layout"));
    };
    let sealed = Prefix::decode(&data[..76])?;
    let p = Prefix::decode(&data[76..])?;
    let contains = |a: Prefix, b: Prefix| {
        a.id == b.id
            && a.through >= b.through
            && a.partitions >= b.partitions
            && a.bytes >= b.bytes
            && (a.through == b.through) == (a.partitions == b.partitions)
            && (a.through == b.through) == (a.bytes == b.bytes)
    };
    if !contains(sealed, p) || indexed.is_some_and(|i| !contains(p, i)) {
        return Err(Error::Corrupt("invalid external or frame proof prefix"));
    }
    if let Some(state) = placement {
        state.check(p)?;
    }
    if let Some(c) = extent {
        c.check(p)?;
        if placement.is_some_and(|s| s.coded_bytes() != u128::from(c.coded)) {
            return Err(Error::Corrupt("extent and placement bytes disagree"));
        }
        if indexed != Some(p) {
            return Err(Error::Corrupt("coded extents require complete proofs"));
        }
    }
    Ok(Some(Routes {
        compact,
        packed,
        sealed,
        external: Some(p),
        indexed,
        placement,
        extent,
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub sealed_through: u64,
    pub sealed_partitions: u64,
    pub through: u64,
    pub partitions: u64,
    pub frame_bytes: u64,
    pub directory_bytes: u64,
    pub file_bytes: u64,
    pub locator_bytes: u64,
}

pub(crate) fn tier_info(db: &impl ReadableDatabase) -> Result<TierInfo> {
    let read = db.begin_read().storage()?;
    let info = schema::read_info(&read)?;
    let routes = marker(&read.open_table(METADATA).storage()?)?;
    coverage_info(info, routes)
}

pub(super) fn coverage_info(info: StoreInfo, routes: Option<Routes>) -> Result<TierInfo> {
    let empty = Prefix::empty(info.store_id);
    let sealed = routes.map_or(empty, |p| p.sealed);
    let p = routes.and_then(|p| p.external).unwrap_or(empty);
    if sealed.id != info.store_id
        || sealed.through > info.head
        || sealed.bytes > info.stored_frame_bytes
    {
        return Err(Error::Corrupt("tier marker and store disagree"));
    }
    let directory_bytes = p.directory_bytes()?;
    Ok(TierInfo {
        store_id: p.id,
        head: info.head,
        sealed_through: sealed.through,
        sealed_partitions: sealed.partitions,
        through: p.through,
        partitions: p.partitions,
        frame_bytes: p.bytes,
        directory_bytes,
        file_bytes: p
            .bytes
            .checked_add(directory_bytes)
            .ok_or(Error::Corrupt("tier bytes overflow"))?,
        locator_bytes: p
            .partitions
            .checked_mul(LOCATOR_BYTES as u64)
            .ok_or(Error::Corrupt("locator count overflow"))?,
    })
}
