//! Selected root, bounded front, shard maps, trusted local gate and work meter.
use super::codec::{CAPSULE, Capsule, FRONT, SECTOR, SHARDS};
use crate::map::Map;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, &'static str>;
const MAGIC: &[u8; 8] = b"QSHOA001";
const HEAD: usize = 64;
const LINK: usize = 36;

pub fn digest(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
pub fn seals(b: &[u8]) -> Vec<[u8; 32]> {
    b.chunks(SECTOR).map(digest).collect()
}
pub fn page_path(cold: &Path, si: usize, page: u32) -> PathBuf {
    cold.join(format!("s{si}")).join(format!("p{page}.bin"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageDesc {
    pub page: u32,
    pub digest: [u8; 32],
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShardDesc {
    pub pages: Vec<PageDesc>,
    pub map: Vec<u8>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub ids: [[u8; 16]; 2],
    pub through: u64,
    pub capsule_len: u64,
    pub shards: Vec<ShardDesc>,
    pub front: Vec<Capsule>,
    pub seals: Vec<[u8; 32]>,
}

impl Root {
    pub fn coverage(&self) -> Result<u64> {
        self.through
            .checked_add(self.front.len() as u64)
            .ok_or("coverage wrap")
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        for id in &self.ids {
            out.extend_from_slice(id);
        }
        out.extend_from_slice(&self.through.to_le_bytes());
        out.extend_from_slice(&self.capsule_len.to_le_bytes());
        out.push(self.front.len() as u8);
        out.push(self.shards.len() as u8);
        out.extend_from_slice(&[0u8; 6]);
        for c in &self.front {
            out.extend_from_slice(&c.encode());
        }
        for s in &self.shards {
            let n = u16::try_from(s.pages.len()).expect("bounded pages");
            let len = u32::try_from(s.map.len()).expect("bounded map");
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            for p in &s.pages {
                out.extend_from_slice(&p.page.to_le_bytes());
                out.extend_from_slice(&p.digest);
            }
            out.extend_from_slice(&s.map);
        }
        for seal in &self.seals {
            out.extend_from_slice(seal);
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() < HEAD || &raw[..8] != MAGIC || raw[58..64].iter().any(|&b| b != 0) {
            return Err("bad root");
        }
        if raw[57] as usize != SHARDS {
            return Err("bad shard count");
        }
        let ids = [
            raw[8..24].try_into().unwrap(),
            raw[24..40].try_into().unwrap(),
        ];
        let through = u64::from_le_bytes(raw[40..48].try_into().unwrap());
        let capsule_len = u64::from_le_bytes(raw[48..56].try_into().unwrap());
        let front_count = usize::from(raw[56]);
        if front_count > FRONT {
            return Err("front too large");
        }
        let coverage = through
            .checked_add(front_count as u64)
            .ok_or("coverage wrap")?;
        if capsule_len != coverage.checked_mul(CAPSULE as u64).ok_or("capsule wrap")? {
            return Err("capsule cut");
        }
        let (mut at, mut front) = (HEAD, Vec::with_capacity(front_count));
        for i in 0..front_count {
            let end = at.checked_add(CAPSULE).ok_or("front wrap")?;
            let bytes: [u8; CAPSULE] = raw.get(at..end).ok_or("front cut")?.try_into().unwrap();
            let c = Capsule::decode(&bytes)?;
            if c.position != through.checked_add(i as u64 + 1).ok_or("front wrap")? {
                return Err("front order");
            }
            front.push(c);
            at = end;
        }
        let mut shards = Vec::with_capacity(SHARDS);
        for _ in 0..SHARDS {
            if raw.get(at..at + 6).is_none() {
                return Err("shard cut");
            }
            let count = usize::from(u16::from_le_bytes(raw[at..at + 2].try_into().unwrap()));
            let map_len = u32::from_le_bytes(raw[at + 2..at + 6].try_into().unwrap()) as usize;
            at += 6;
            if count > u8::MAX as usize {
                return Err("too many pages");
            }
            let links = count.checked_mul(LINK).ok_or("pages wrap")?;
            if raw.get(at..at + links).is_none() {
                return Err("page links cut");
            }
            let mut pages = Vec::with_capacity(count);
            for _ in 0..count {
                let page = u32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
                pages.push(PageDesc {
                    page,
                    digest: raw[at + 4..at + LINK].try_into().unwrap(),
                });
                at += LINK;
            }
            if pages.windows(2).any(|p| p[0].page >= p[1].page) {
                return Err("page order");
            }
            let end = at.checked_add(map_len).ok_or("map wrap")?;
            let map = raw.get(at..end).ok_or("map cut")?.to_vec();
            at = end;
            if count == 0 {
                if !map.is_empty() {
                    return Err("empty map bytes");
                }
            } else {
                if Map::decode(&map).map_err(|_| "bad map")?.runs() as usize != count {
                    return Err("wrong map runs");
                }
            }
            shards.push(ShardDesc { pages, map });
        }
        let rest = raw.get(at..).ok_or("seal cut")?;
        let expected = usize::try_from(capsule_len.div_ceil(SECTOR as u64))
            .ok()
            .and_then(|n| n.checked_mul(32))
            .ok_or("seal wrap")?;
        if rest.len() != expected {
            return Err("seal count");
        }
        Ok(Self {
            ids,
            through,
            capsule_len,
            shards,
            front,
            seals: rest.as_chunks::<32>().0.to_vec(),
        })
    }
}

pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let outstanding = cut.checked_sub(covered).ok_or("coverage beyond cut")?;
    let total = outstanding.checked_add(offer).ok_or("position wrap")?;
    if total <= 8 { Ok(total) } else { Err("ninth") }
}

pub fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

#[derive(Clone, Debug)]
pub struct Gate {
    selected: [u8; 32],
    policy: u64,
    allowed: bool,
}
impl Gate {
    pub fn selected(root: &Root) -> Self {
        Self {
            selected: digest(&root.encode()),
            policy: 0,
            allowed: true,
        }
    }
    pub fn policy(&self) -> u64 {
        self.policy
    }
    pub fn selected_digest(&self) -> [u8; 32] {
        self.selected
    }
    pub fn allowed(&self) -> bool {
        self.allowed
    }
    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        self.policy = self.policy.checked_add(1).ok_or("policy wrap")?;
        self.allowed = allowed;
        Ok(())
    }
    pub fn check_bytes(&self, bytes: &[u8]) -> Result<()> {
        if !self.allowed {
            return Err("denied");
        }
        if self.selected != digest(bytes) {
            return Err("stale");
        }
        Ok(())
    }
    pub fn check_root(&self, root: &Root) -> Result<()> {
        self.check_bytes(&root.encode())
    }
    pub fn publish(
        &mut self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        m: &mut Meter,
    ) -> Result<()> {
        self.check_root(before)?;
        if root.ids != before.ids
            || root.through < before.through
            || root.capsule_len < before.capsule_len
            || root.coverage()? < before.coverage()?
        {
            return Err("wrong predecessor");
        }
        let bytes = root.encode();
        if Root::decode(&bytes)? != *root {
            return Err("bad root");
        }
        for home in homes {
            let (stage, current) = (home.join("stage"), home.join("current"));
            let mut f = File::create_new(&stage).map_err(|_| "stage exists")?;
            f.write_all(&bytes).map_err(|_| "home write")?;
            f.sync_all().map_err(|_| "home sync")?;
            let read = fs::read(&stage).map_err(|_| "home readback")?;
            if read != bytes {
                return Err("home readback mismatch");
            }
            m.home_readback += read.len() as u64;
            fs::rename(&stage, &current).map_err(|_| "home rename")?;
            File::open(home)
                .and_then(|d| d.sync_all())
                .map_err(|_| "home dir sync")?;
            m.home_write += bytes.len() as u64;
        }
        self.selected = digest(&bytes);
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, serde::Serialize)]
pub struct Meter {
    pub cleanup_read: u64,
    pub counter_read: u64,
    pub counter_write: u64,
    pub flush_verify_bytes: u64,
    pub startup_read: u64,
    pub verify_read: u64,
    pub update_read: u64,
    pub page_read_sectors: u64,
    pub capsule_read_sectors: u64,
    pub straddle_reads: u64,
    pub home_write: u64,
    pub home_readback: u64,
    pub capsule_write: u64,
    pub capsule_write_calls: u64,
    pub page_write_sectors: u64,
    pub page_write_calls: u64,
    pub shard_rebuilds: u64,
    pub map_rebuilds: u64,
    pub rebuild_pages_read: u64,
    pub retired_pages: u64,
    pub retired_bytes: u64,
    pub abandoned_pages: u64,
    pub abandoned_bytes: u64,
    pub fault_write: u64,
}
