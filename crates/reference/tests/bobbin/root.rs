//! Bounded selected root, immutable path links, region descriptors and gate.
use super::codec::{
    self, CAPSULE_BYTES, FRONT, Front, MAX_PAGES, MAX_REGION_MEMBERS, MAX_TOTAL, PAGE_BYTES,
    SHARDS, SLOTS_PER_PAGE,
};
use crate::map::Map;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub type Result<T> = std::result::Result<T, &'static str>;
const ROOT_MAGIC: &[u8; 8] = b"QBOB0001";
pub use super::gate::Gate;
const PATH_MAGIC: &[u8; 8] = b"QBPATH01";
const REGION_MAGIC: &[u8; 8] = b"QREG0001";
pub const ROOT_HEAD: usize = 56;
pub const ROOT_FIXED: usize = ROOT_HEAD + 80;
pub const PATH_BYTES: usize = 512;
pub const PATH_SLOTS: usize = 4;
pub const LINK_BYTES: usize = 40;
pub const IDENTITY_HEIGHT: u8 = 2;
pub const TAPE_HEIGHT: u8 = 4;

pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Link {
    pub file: u32,
    pub digest: [u8; 32],
    pub bytes: u32,
}

impl Link {
    pub fn encode(&self) -> [u8; LINK_BYTES] {
        let mut out = [0u8; LINK_BYTES];
        out[..4].copy_from_slice(&self.file.to_le_bytes());
        out[4..36].copy_from_slice(&self.digest);
        out[36..40].copy_from_slice(&self.bytes.to_le_bytes());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        let link = Self {
            file: u32::from_le_bytes(raw[..4].try_into().unwrap()),
            digest: raw[4..36].try_into().unwrap(),
            bytes: u32::from_le_bytes(raw[36..40].try_into().unwrap()),
        };
        if link.file == 0 || link.bytes == 0 {
            return Err("bad link");
        }
        Ok(link)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathNode {
    pub level: u8,
    pub slots: [Option<Link>; PATH_SLOTS],
}

impl PathNode {
    pub fn empty(level: u8) -> Self {
        Self {
            level,
            slots: [None; PATH_SLOTS],
        }
    }

    pub fn encode(&self) -> Result<[u8; PATH_BYTES]> {
        if !(1..=TAPE_HEIGHT).contains(&self.level) {
            return Err("path level");
        }
        let mut out = [0u8; PATH_BYTES];
        out[..8].copy_from_slice(PATH_MAGIC);
        out[8] = self.level;
        for (i, slot) in self.slots.iter().enumerate() {
            let at = 16 + i * 41;
            if let Some(link) = slot {
                out[at] = 1;
                out[at + 1..at + 41].copy_from_slice(&link.encode());
            }
        }
        Ok(out)
    }

    pub fn decode(raw: &[u8; PATH_BYTES]) -> Result<Self> {
        if &raw[..8] != PATH_MAGIC
            || raw[9..16].iter().any(|&b| b != 0)
            || raw[180..].iter().any(|&b| b != 0)
        {
            return Err("bad path node");
        }
        let level = raw[8];
        if !(1..=TAPE_HEIGHT).contains(&level) {
            return Err("path level");
        }
        let mut slots = [None; PATH_SLOTS];
        for (i, slot) in slots.iter_mut().enumerate() {
            let at = 16 + i * 41;
            match raw[at] {
                0 => {
                    if raw[at + 1..at + 41].iter().any(|&b| b != 0) {
                        return Err("bad path slot");
                    }
                }
                1 => *slot = Some(Link::decode(&raw[at + 1..at + 41])?),
                _ => return Err("path tag"),
            }
        }
        Ok(Self { level, slots })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageDesc {
    pub file: u32,
    pub digest: [u8; 32],
}

impl PageDesc {
    pub fn encode(self) -> [u8; 36] {
        let mut out = [0u8; 36];
        out[..4].copy_from_slice(&self.file.to_le_bytes());
        out[4..36].copy_from_slice(&self.digest);
        out
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() != 36 {
            return Err("page desc width");
        }
        let desc = Self {
            file: u32::from_le_bytes(raw[..4].try_into().unwrap()),
            digest: raw[4..36].try_into().unwrap(),
        };
        if desc.file == 0 {
            return Err("bad page link");
        }
        Ok(desc)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegionDesc {
    pub id: u8,
    pub members: u32,
    pub pages: Vec<PageDesc>,
    pub map: Vec<u8>,
}

impl RegionDesc {
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        let map_len = u32::try_from(self.map.len()).map_err(|_| "map length")?;
        let mut out = Vec::new();
        out.extend_from_slice(REGION_MAGIC);
        out.push(self.id);
        out.extend_from_slice(&(self.pages.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.members.to_le_bytes());
        out.extend_from_slice(&map_len.to_le_bytes());
        out.extend_from_slice(&[0u8; 5]);
        for page in &self.pages {
            out.extend_from_slice(&page.encode());
        }
        out.extend_from_slice(&self.map);
        Ok(out)
    }

    fn check(&self) -> Result<()> {
        if self.id as usize >= SHARDS
            || self.pages.len() > MAX_PAGES
            || self.members as usize > MAX_REGION_MEMBERS
        {
            return Err("region bound");
        }
        if self.pages.is_empty() {
            if self.members != 0 || !self.map.is_empty() {
                return Err("empty region shape");
            }
            return Ok(());
        }
        let capacity = self.pages.len() * SLOTS_PER_PAGE;
        let floor = (self.pages.len() - 1) * SLOTS_PER_PAGE;
        if self.members as usize <= floor || self.members as usize > capacity {
            return Err("region occupancy");
        }
        let map = Map::decode(&self.map).map_err(|_| "bad region map")?;
        if map.runs() as usize != self.pages.len() {
            return Err("wrong map runs");
        }
        Ok(())
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() < 24 || &raw[..8] != REGION_MAGIC {
            return Err("bad region");
        }
        let id = raw[8];
        let count = usize::from(u16::from_le_bytes(raw[9..11].try_into().unwrap()));
        let members = u32::from_le_bytes(raw[11..15].try_into().unwrap());
        let map_len = u32::from_le_bytes(raw[15..19].try_into().unwrap()) as usize;
        if raw[19..24].iter().any(|&b| b != 0) || count > MAX_PAGES {
            return Err("region header");
        }
        let pages_end = 24 + count * 36;
        let end = pages_end.checked_add(map_len).ok_or("region wrap")?;
        if end != raw.len() {
            return Err("region length");
        }
        let mut pages = Vec::with_capacity(count);
        for chunk in raw[24..pages_end].as_chunks::<36>().0 {
            pages.push(PageDesc::decode(chunk)?);
        }
        let result = Self {
            id,
            members,
            pages,
            map: raw[pages_end..end].to_vec(),
        };
        result.check()?;
        Ok(result)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub ids: [[u8; 16]; 2],
    pub through: u64,
    pub front: Vec<Front>,
    pub identity: Link,
    pub tape: Link,
}

impl Root {
    pub fn coverage(&self) -> Result<u64> {
        let coverage = self
            .through
            .checked_add(self.front.len() as u64)
            .ok_or("coverage wrap")?;
        if coverage > MAX_TOTAL {
            return Err("total overflow");
        }
        Ok(coverage)
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let coverage = self.coverage()?;
        if self.through > MAX_TOTAL || self.front.len() > FRONT || coverage > MAX_TOTAL {
            return Err("root bound");
        }
        let mut names = Vec::new();
        for f in &self.front {
            if names.contains(&f.name) {
                return Err("duplicate front");
            }
            names.push(f.name);
            if f.capsule.region as usize >= SHARDS || f.capsule.slot as usize >= MAX_REGION_MEMBERS
            {
                return Err("front handle");
            }
        }
        let mut out = vec![0u8; ROOT_FIXED];
        out[..8].copy_from_slice(ROOT_MAGIC);
        out[8..24].copy_from_slice(&self.ids[0]);
        out[24..40].copy_from_slice(&self.ids[1]);
        out[40..48].copy_from_slice(&self.through.to_le_bytes());
        out[48] = self.front.len() as u8;
        out[56..96].copy_from_slice(&self.identity.encode());
        out[96..136].copy_from_slice(&self.tape.encode());
        for f in &self.front {
            out.extend_from_slice(&f.encode());
        }
        Ok(out)
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() < ROOT_FIXED || &raw[..8] != ROOT_MAGIC || raw[49..56].iter().any(|&b| b != 0)
        {
            return Err("bad root");
        }
        let ids = [
            raw[8..24].try_into().unwrap(),
            raw[24..40].try_into().unwrap(),
        ];
        let through = u64::from_le_bytes(raw[40..48].try_into().unwrap());
        let count = usize::from(raw[48]);
        if count > FRONT || raw.len() != ROOT_FIXED + count * 104 {
            return Err("root cut");
        }
        let identity = Link::decode(&raw[56..96])?;
        let tape = Link::decode(&raw[96..136])?;
        let mut front = Vec::with_capacity(count);
        let mut names = Vec::new();
        for chunk in raw[ROOT_FIXED..].as_chunks::<104>().0 {
            let f = Front::decode(chunk)?;
            if names.contains(&f.name) {
                return Err("duplicate front");
            }
            names.push(f.name);
            front.push(f);
        }
        let root = Self {
            ids,
            through,
            front,
            identity,
            tape,
        };
        root.coverage()?;
        if through > MAX_TOTAL {
            return Err("through bound");
        }
        Ok(root)
    }
}

pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let outstanding = cut.checked_sub(covered).ok_or("coverage beyond cut")?;
    let total = outstanding.checked_add(offer).ok_or("position overflow")?;
    if total <= FRONT as u64 {
        Ok(total)
    } else {
        Err("ninth")
    }
}

pub fn admit_member(region_members: u32) -> Result<u32> {
    if region_members as usize >= MAX_REGION_MEMBERS {
        return Err("region full");
    }
    let next = region_members.checked_add(1).ok_or("slot overflow")?;
    let pages = (next as usize).div_ceil(SLOTS_PER_PAGE);
    if pages > MAX_PAGES {
        return Err("page overflow");
    }
    Ok(next)
}

pub fn admit_total(through: u64, offer: u64) -> Result<u64> {
    let total = through.checked_add(offer).ok_or("ordinal overflow")?;
    if total > MAX_TOTAL {
        return Err("total overflow");
    }
    Ok(total)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Meter {
    pub path_reads: u64,
    pub path_bytes: u64,
    pub path_writes: u64,
    pub path_write_bytes: u64,
    pub leaf_reads: u64,
    pub leaf_bytes: u64,
    pub leaf_writes: u64,
    pub leaf_write_bytes: u64,
    pub page_reads: u64,
    pub page_bytes: u64,
    pub page_writes: u64,
    pub page_write_bytes: u64,
    pub tape_reads: u64,
    pub tape_bytes: u64,
    pub tape_writes: u64,
    pub tape_write_bytes: u64,
    pub blob_reads: u64,
    pub blob_read_bytes: u64,
    pub blob_writes: u64,
    pub blob_write_bytes: u64,
    pub peak_blob_bytes: u64,
    pub abandoned_home_bytes: u64,
    pub blob_readback_bytes: u64,
    pub startup_read: u64,
    pub home_write: u64,
    pub home_readback: u64,
    pub home_dir_sync: u64,
    pub validation_read_bytes: u64,
    pub map_build_bytes: u64,
    pub region_compiles: u64,
    pub pages_scanned: u64,
    pub names_checked: u64,
    pub map_results_checked: u64,
    pub metadata_write_bytes: u64,
    pub retired_files: u64,
    pub retired_bytes: u64,
    pub abandoned_files: u64,
    pub abandoned_bytes: u64,
    pub fault_write: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::BobbinCapsule;

    #[test]
    fn root_and_path_widths_are_bounded() {
        let node = PathNode::empty(2).encode().unwrap();
        assert_eq!(node.len(), PATH_BYTES);
        assert_eq!(PathNode::decode(&node).unwrap(), PathNode::empty(2));
        let link = Link {
            file: 1,
            digest: [3; 32],
            bytes: PAGE_BYTES as u32,
        };
        assert_eq!(Link::decode(&link.encode()).unwrap(), link);
        let root = Root {
            ids: [[1; 16], [2; 16]],
            through: 0,
            front: Vec::new(),
            identity: link,
            tape: link,
        };
        assert_eq!(root.encode().unwrap().len(), ROOT_FIXED);
        let mut out = [0u8; CAPSULE_BYTES];
        out[0] = 1;
        out[75] = 0;
        assert!(BobbinCapsule::decode(&out).is_ok());
        assert_eq!(codec::CAPSULE_BYTES, 88);
    }
}
