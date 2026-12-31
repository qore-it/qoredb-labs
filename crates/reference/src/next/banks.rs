//! A pair belongs to one live page throughout its life. The tree never
//! merges pages. On split, only the first successor inherits the pair.
mod manifest;
pub(super) use manifest::Plan;
#[cfg(test)]
mod tests;

use super::{
    Blob, Disk, Error, Head, INDEX_BANK_BYTES as BANK, INDEX_PAIRS_PER_EXTENT as WIDTH,
    IndexLayout, Lane, Layout, Result, StoreId, disk::digest, journal::boundary,
};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
    path::PathBuf,
};

const CAPACITY: u64 = 1 << 63;
const EXTENT_BYTES: u64 = BANK * 2 * WIDTH;
pub(super) const HEADER: usize = 36;

pub(super) fn check_layout(head: &Head) -> Result<()> {
    if head.schema != head.index.schema() || head.pairs > CAPACITY {
        return Err(Error::Corrupt("index format or allocator watermark"));
    }
    let live = head.order.count() != 0 || head.requests.count() != 0 || head.state.count() != 0;
    if (head.pairs != 0) != (head.index == IndexLayout::Paired && live) {
        return Err(Error::Corrupt("index pair coverage"));
    }
    Ok(())
}

pub(super) fn address(pairs: &mut u64, old: Option<&Blob>) -> Result<u64> {
    if let Some(old) = old {
        if old.lane != Lane::Index || old.id / 2 >= *pairs {
            return Err(Error::Corrupt("unallocated predecessor"));
        }
        return Ok(old.id ^ 1);
    }
    if *pairs >= CAPACITY {
        return Err(Error::Limit("index pairs exhausted"));
    }
    let id = *pairs * 2;
    *pairs += 1;
    Ok(id)
}

fn extent(id: u64) -> u64 {
    id / 2 / WIDTH
}
fn offset(id: u64) -> u64 {
    (id % (2 * WIDTH)) * BANK
}
fn path(layout: &Layout, segment: u64) -> PathBuf {
    layout
        .lane(Lane::Index)
        .join(format!("extent-{segment:016x}.bin"))
}
fn header(domain: StoreId, revision: u64, id: u64, size: u32) -> [u8; HEADER] {
    let mut out = [0; HEADER];
    out[..16].copy_from_slice(&domain.0);
    out[16..24].copy_from_slice(&revision.to_le_bytes());
    out[24..32].copy_from_slice(&id.to_le_bytes());
    out[32..].copy_from_slice(&size.to_le_bytes());
    out
}
pub(super) fn frame(domain: StoreId, revision: u64, id: u64, raw: Vec<u8>) -> Result<Vec<u8>> {
    if raw.is_empty() || raw.len() > BANK as usize - HEADER {
        return Err(Error::Limit("index bank size"));
    }
    let mut bytes = Vec::with_capacity(HEADER + raw.len());
    bytes.extend(header(domain, revision, id, raw.len() as u32));
    bytes.extend(raw);
    Ok(bytes)
}

pub(super) fn unframe(domain: StoreId, pin: &Blob, mut raw: Vec<u8>) -> Result<Vec<u8>> {
    if raw.len() <= HEADER
        || raw.len() > BANK as usize
        || raw.len() as u64 != pin.bytes
        || raw[..HEADER] != header(domain, pin.revision, pin.id, (raw.len() - HEADER) as u32)
    {
        return Err(Error::Corrupt("misdirected index page"));
    }
    Ok(raw.split_off(HEADER))
}

fn existing(layout: &Layout, segment: u64, write: bool) -> Result<File> {
    let name = path(layout, segment);
    let meta = name.symlink_metadata()?;
    if !meta.is_file() || meta.len() != EXTENT_BYTES {
        return Err(Error::Corrupt("index extent size or type"));
    }
    Ok(OpenOptions::new().read(true).write(write).open(name)?)
}

pub(super) fn read(disk: &mut Disk, pin: &Blob, pairs: u64) -> Result<Vec<u8>> {
    pin.validate()?;
    if pin.lane != Lane::Index || pin.id / 2 >= pairs || pin.bytes > BANK {
        return Err(Error::Corrupt("index bank bounds"));
    }
    disk.work.index_reads += 1;
    let file = existing(&disk.layout, extent(pin.id), false)?;
    let mut raw = vec![0; pin.bytes as usize];
    file.read_exact_at(&mut raw, offset(pin.id))?;
    disk.work.index_read_bytes += pin.bytes;
    if digest(&raw) != pin.digest {
        return Err(Error::Corrupt("index bank digest"));
    }
    Ok(raw)
}

impl Plan {
    fn new_extents(&self) -> std::ops::Range<u64> {
        self.base.div_ceil(WIDTH)..self.pairs.div_ceil(WIDTH)
    }
    pub fn preflight(&self, layout: &Layout) -> Result<()> {
        for segment in self.new_extents() {
            match path(layout, segment).symlink_metadata() {
                Ok(_) => return Err(Error::Corrupt("occupied index extent")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    pub fn abandon(&self, disk: &mut Disk) -> Result<()> {
        // An old extent may contain junk in unselected banks. No reader
        // can pick those bytes by timestamp, revision or high-water alone.
        for segment in self.new_extents() {
            disk.discard(&path(&disk.layout, segment))?;
        }
        if !self.new_extents().is_empty() {
            disk.sync_lane(Lane::Index)?;
        }
        Ok(())
    }
    pub fn install(&self, disk: &mut Disk, writes: &[(Blob, Vec<u8>)]) -> Result<()> {
        let mut groups = BTreeMap::<u64, Vec<(&Blob, &[u8])>>::new();
        for (pin, raw) in writes {
            if pin.lane == Lane::Index {
                groups.entry(extent(pin.id)).or_default().push((pin, raw));
            }
        }
        for (segment, group) in groups {
            let file = if self.new_extents().contains(&segment) {
                let f = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(path(&disk.layout, segment))?;
                f.set_len(EXTENT_BYTES)?;
                disk.work.index_created += 1;
                boundary("extent-created");
                f
            } else {
                existing(&disk.layout, segment, true)?
            };
            for &(pin, raw) in &group {
                let start = offset(pin.id);
                #[cfg(test)]
                if super::crash::stopping("torn-bank") {
                    file.write_all_at(&raw[..raw.len() / 2], start)?;
                    boundary("torn-bank");
                }
                file.write_all_at(raw, start)?;
                disk.work.index_writes += 1;
                disk.work.index_write_bytes += pin.bytes;
                disk.work.index_reused += u64::from(pin.id / 2 < self.base);
                boundary("bank-written");
            }
            boundary("before-index-sync");
            file.sync_all()?;
            disk.work.index_syncs += 1;
            boundary("after-index-sync");
            for (pin, raw) in group {
                let mut checked = vec![0; raw.len()];
                file.read_exact_at(&mut checked, offset(pin.id))?;
                if checked != raw || digest(&checked) != pin.digest {
                    return Err(Error::Corrupt("index bank readback"));
                }
                disk.work.readback_bytes += pin.bytes;
            }
        }
        if !self.new_extents().is_empty() {
            disk.sync_lane(Lane::Index)?;
        }
        Ok(())
    }
}
