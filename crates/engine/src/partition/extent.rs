use super::*;
use crate::tier::{REFERENCE_BYTES, extent_layout};
use sha2::{Digest, Sha256};

mod publish;
mod unit;
pub(crate) use publish::ExtentTransfer;
pub(super) use unit::Unit;
const TAG: &[u8; 4] = b"QBE1";
const MARKER: usize = 64;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Census {
    pub width: usize,
    pub extents: u64,
    pub files: u64,
    pub coded: u64,
}

impl Census {
    pub fn wrap(self, inner: Vec<u8>) -> Vec<u8> {
        let mut data = Vec::with_capacity(MARKER + inner.len());
        data.extend_from_slice(TAG);
        data.extend_from_slice(&(self.width as u32).to_be_bytes());
        for count in [self.extents, self.files, self.coded] {
            data.extend_from_slice(&count.to_be_bytes());
        }
        data.extend_from_slice(&inner);
        data.extend_from_slice(&Sha256::digest(&data));
        data
    }

    pub fn split(data: &[u8]) -> Result<(Option<Self>, &[u8])> {
        if !data.starts_with(TAG) {
            return Ok((None, data));
        }
        if !(MARKER + 232..=MARKER + 268 + 172).contains(&data.len()) {
            return Err(Error::Corrupt("invalid extent marker length"));
        }
        let (body, hash) = data.split_at(data.len() - 32);
        if Sha256::digest(body).as_slice() != hash {
            return Err(Error::Corrupt("extent checksum mismatch"));
        }
        let width = u32::from_be_bytes(body[4..8].try_into().expect("width")) as usize;
        let values = body[8..32].as_chunks::<8>().0;
        Ok((
            Some(Self {
                width,
                extents: u64::from_be_bytes(values[0]),
                files: u64::from_be_bytes(values[1]),
                coded: u64::from_be_bytes(values[2]),
            }),
            &body[32..],
        ))
    }

    pub fn check(self, p: Prefix) -> Result<()> {
        let n = p.partitions;
        let bytes = p
            .bytes
            .checked_add(p.directory_bytes()?)
            .ok_or(Error::Corrupt("extent prefix overflow"))?;
        if !(2..=256).contains(&self.width)
            || self.extents > n
            || n.div_ceil(self.width as u64) > self.extents
            || !(4 * u128::from(self.extents)..=8 * u128::from(self.extents))
                .contains(&u128::from(self.files))
            || !self.coded.is_multiple_of(4)
            || !(bytes..=bytes.saturating_add(n)).contains(&(self.coded / 2))
            || n.checked_mul(REFERENCE_BYTES as u64).is_none()
        {
            return Err(Error::Corrupt("coded extent census disagrees with prefix"));
        }
        Ok(())
    }

    pub fn add(&mut self, loc: Locator) -> Result<()> {
        let part = loc
            .extent
            .ok_or(Error::Corrupt("missing extent reference"))?;
        if part.index == 0 {
            self.extents = self
                .extents
                .checked_add(1)
                .ok_or(Error::Corrupt("extent count overflow"))?;
            self.files = self
                .files
                .checked_add(part.files as u64)
                .ok_or(Error::Corrupt("extent file count overflow"))?;
        }
        self.coded = self
            .coded
            .checked_add(4 * loc.len().div_ceil(2) as u64)
            .ok_or(Error::Corrupt("extent byte overflow"))?;
        Ok(())
    }

    pub fn remove(&mut self, loc: Locator) -> Result<()> {
        let part = loc.extent.ok_or(Error::Corrupt("missing backup extent"))?;
        if part.index == 0 {
            self.extents = self
                .extents
                .checked_sub(1)
                .ok_or(Error::Corrupt("extent count underflow"))?;
            self.files = self
                .files
                .checked_sub(part.files as u64)
                .ok_or(Error::Corrupt("extent file count underflow"))?;
        }
        self.coded = self
            .coded
            .checked_sub(4 * loc.len().div_ceil(2) as u64)
            .ok_or(Error::Corrupt("extent charge underflow"))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeExtentStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub width: u64,
    pub durable: bool,
    pub extents: u64,
    pub files: u64,
    pub coded_bytes: u64,
    pub marker_bytes: u64,
    pub reference_bytes: u64,
}

impl Store {
    pub fn with_code_extents(mut self, width: usize) -> Result<Self> {
        if !(2..=256).contains(&width) {
            return Err(Error::Invalid("code extent ranges must be 2..=256"));
        }
        let status = self.code_extents()?;
        let tier = self
            .tier
            .as_mut()
            .filter(|t| t.coded())
            .ok_or(Error::Invalid("code extents require --tier-code"))?;
        if status.external_ranges > 0 && status.width != width as u64 {
            return Err(Error::Invalid(
                "code extent width conflicts with the external prefix",
            ));
        }
        tier.set_extent_width(width);
        Ok(self)
    }

    pub fn code_extents(&self) -> Result<CodeExtentStatus> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("code extents require an ordinary store"));
        }
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let routes = marker(&read.open_table(METADATA).storage()?)?;
            let info = routes::coverage_info(schema::read_info(&read)?, routes)?;
            let stored = routes.and_then(|r| r.extent);
            let census = stored.unwrap_or_default();
            let width = stored.map_or_else(
                || self.tier.as_ref().map_or(0, Tier::extent_width),
                |c| c.width,
            );
            Ok(CodeExtentStatus {
                store_id: info.store_id,
                head: info.head,
                external_through: info.through,
                external_ranges: info.partitions,
                external_bytes: info.file_bytes,
                width: width as u64,
                durable: stored.is_some(),
                extents: census.extents,
                files: census.files,
                coded_bytes: census.coded,
                marker_bytes: if stored.is_some() { MARKER as u64 } else { 0 },
                reference_bytes: if stored.is_some() {
                    info.partitions * REFERENCE_BYTES as u64
                } else {
                    0
                },
            })
        })
    }
}

pub(super) fn verify_layout(after: u64, locs: &[Locator]) -> Result<()> {
    let mut expected = locs.to_vec();
    extent_layout(after, &mut expected)?;
    if expected != locs {
        return Err(Error::Corrupt("coded extent directory mismatch"));
    }
    Ok(())
}

/// Carry only the unfinished directory when a page cuts an extent.
#[derive(Default)]
pub(super) struct Walk {
    census: Census,
    group: Vec<Locator>,
    after: u64,
}

impl Walk {
    pub fn start(census: Census) -> Self {
        Self {
            census: Census {
                width: census.width,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    pub fn visit(&mut self, key: u64, loc: Locator) -> Result<()> {
        let e = loc.extent.ok_or(Error::Corrupt("lost extent assignment"))?;
        if e.after != self.after
            || e.index != self.group.len()
            || e.count > self.census.width
            || self
                .group
                .first()
                .and_then(|l| l.extent)
                .is_some_and(|p| p.id != e.id || p.count != e.count)
        {
            return Err(Error::Corrupt("nonconsecutive extent reference"));
        }
        self.group.push(loc);
        self.census.add(loc)?;
        if self.group.len() == e.count {
            verify_layout(self.after, &self.group)?;
            self.group.clear();
            self.after = key;
        }
        Ok(())
    }
    pub fn finish(&self, total: Census) -> Result<()> {
        if !self.group.is_empty() || self.census != total {
            return Err(Error::Corrupt("extent totals disagree with inventory"));
        }
        Ok(())
    }
}
