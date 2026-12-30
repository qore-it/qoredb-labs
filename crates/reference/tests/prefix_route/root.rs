//! Serialized selection, trusted local gate and observed work meter.
use super::codec::{CAPSULE, Capsule, FRONT, RECENT_SLOTS, SECTOR};
use super::route::{REGIONS, RegionRoute};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, &'static str>;
const MAGIC: &[u8; 8] = b"QPFR0001";
const HEAD: usize = 64;
const RECENT: usize = 44;
const PERM: usize = 36;

pub fn digest(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
pub fn seals(b: &[u8]) -> Vec<[u8; 32]> {
    b.chunks(SECTOR).map(digest).collect()
}
pub fn page_path(cold: &Path, page: u32) -> PathBuf {
    cold.join("pages").join(format!("p{page}.bin"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageDesc {
    pub page: u32,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecentDesc {
    pub page: u32,
    pub digest: [u8; 32],
    pub base: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub ids: [[u8; 16]; 2],
    pub through: u64,
    pub capsule_len: u64,
    pub front: Vec<Capsule>,
    pub recent: Vec<RecentDesc>,
    pub perm: Vec<PageDesc>,
    pub regions: Vec<RegionRoute>,
    // Only an explicitly covered empty region may skip its cold probe.
    pub empty: u8,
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
        out.push(self.regions.len() as u8);
        out.extend_from_slice(&(self.recent.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.perm.len() as u16).to_le_bytes());
        out.extend_from_slice(&[self.empty, 0]);
        for c in &self.front {
            out.extend_from_slice(&c.encode());
        }
        for d in &self.recent {
            out.extend_from_slice(&d.page.to_le_bytes());
            out.extend_from_slice(&d.digest);
            out.extend_from_slice(&d.base.to_le_bytes());
        }
        for d in &self.perm {
            out.extend_from_slice(&d.page.to_le_bytes());
            out.extend_from_slice(&d.digest);
        }
        for region in &self.regions {
            let bytes = region.encode().expect("bounded region route");
            let len = u32::try_from(bytes.len()).expect("bounded route length");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        for seal in &self.seals {
            out.extend_from_slice(seal);
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() < HEAD || &raw[..8] != MAGIC || raw[63] != 0 {
            return Err("bad root");
        }
        let ids = [
            raw[8..24].try_into().unwrap(),
            raw[24..40].try_into().unwrap(),
        ];
        let through = u64::from_le_bytes(raw[40..48].try_into().unwrap());
        let capsule_len = u64::from_le_bytes(raw[48..56].try_into().unwrap());
        let front_count = usize::from(raw[56]);
        let region_count = usize::from(raw[57]);
        let recent_count = usize::from(u16::from_le_bytes(raw[58..60].try_into().unwrap()));
        let perm_count = usize::from(u16::from_le_bytes(raw[60..62].try_into().unwrap()));
        if front_count > FRONT || region_count > REGIONS as usize {
            return Err("root bound");
        }
        let coverage = through
            .checked_add(front_count as u64)
            .ok_or("coverage wrap")?;
        if capsule_len != coverage.checked_mul(CAPSULE as u64).ok_or("capsule wrap")? {
            return Err("capsule cut");
        }
        let mut at = HEAD;
        let take = |at: &mut usize, n: usize| -> Result<&[u8]> {
            let end = at.checked_add(n).ok_or("root wrap")?;
            let out = raw.get(*at..end).ok_or("root cut")?;
            *at = end;
            Ok(out)
        };
        let mut front = Vec::with_capacity(front_count);
        for i in 0..front_count {
            let bytes: [u8; CAPSULE] = take(&mut at, CAPSULE)?.try_into().unwrap();
            let c = Capsule::decode(&bytes)?;
            if c.position != through + i as u64 + 1 {
                return Err("front order");
            }
            front.push(c);
        }
        let mut recent = Vec::with_capacity(recent_count);
        for _ in 0..recent_count {
            let chunk = take(&mut at, RECENT)?;
            recent.push(RecentDesc {
                page: u32::from_le_bytes(chunk[..4].try_into().unwrap()),
                digest: chunk[4..36].try_into().unwrap(),
                base: u64::from_le_bytes(chunk[36..44].try_into().unwrap()),
            });
        }
        let mut perm = Vec::with_capacity(perm_count);
        for _ in 0..perm_count {
            let chunk = take(&mut at, PERM)?;
            perm.push(PageDesc {
                page: u32::from_le_bytes(chunk[..4].try_into().unwrap()),
                digest: chunk[4..36].try_into().unwrap(),
            });
        }
        let mut regions = Vec::with_capacity(region_count);
        for _ in 0..region_count {
            let len = u32::from_le_bytes(take(&mut at, 4)?.try_into().unwrap()) as usize;
            let route = RegionRoute::decode(take(&mut at, len)?)?;
            if regions.iter().any(|r: &RegionRoute| r.id >= route.id) {
                return Err("region order");
            }
            regions.push(route);
        }
        let rest = raw.get(at..).ok_or("seal cut")?;
        let expected = usize::try_from(capsule_len.div_ceil(SECTOR as u64))
            .ok()
            .and_then(|n| n.checked_mul(32))
            .ok_or("seal wrap")?;
        if rest.len() != expected {
            return Err("seal count");
        }
        let result = Self {
            ids,
            through,
            capsule_len,
            front,
            recent,
            perm,
            regions,
            empty: raw[62],
            seals: rest.as_chunks::<32>().0.to_vec(),
        };
        result.check_directory()?;
        Ok(result)
    }

    pub fn check_directory(&self) -> Result<()> {
        let mut seen = self.empty;
        for r in &self.regions {
            if r.id >= REGIONS || seen & (1 << r.id) != 0 {
                return Err("region conflict");
            }
            seen |= 1 << r.id;
        }
        if seen != (1 << REGIONS) - 1 {
            return Err("missing-route");
        }
        if self.recent.windows(2).any(|w| w[0].base >= w[1].base)
            || self
                .recent
                .iter()
                .any(|d| d.base >= self.through || !d.base.is_multiple_of(RECENT_SLOTS as u64))
        {
            return Err("recent base");
        }
        Ok(())
    }

    pub fn recent_page(&self, label: u16) -> Result<&RecentDesc> {
        let base = u64::from(label) * RECENT_SLOTS as u64;
        self.recent
            .binary_search_by_key(&base, |desc| desc.base)
            .map(|idx| &self.recent[idx])
            .map_err(|_| "missing-target")
    }

    pub fn route(&self, id: u8) -> Result<&RegionRoute> {
        self.regions
            .iter()
            .find(|r| r.id == id)
            .ok_or("missing-route")
    }
}

pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let outstanding = cut.checked_sub(covered).ok_or("coverage beyond cut")?;
    let total = outstanding.checked_add(offer).ok_or("position wrap")?;
    if total <= 8 { Ok(total) } else { Err("ninth") }
}

#[derive(Clone, Debug)]
pub struct Gate {
    selected: [u8; 32],
    slot: bool,
    policy: u64,
    allowed: bool,
}
impl Gate {
    pub fn selected(root: &Root) -> Self {
        Self {
            selected: digest(&root.encode()),
            slot: false,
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
    pub fn path(&self, home: &Path, selected: bool) -> PathBuf {
        home.join(if self.slot == selected {
            "root1"
        } else {
            "root0"
        })
    }
    pub fn publish(
        &mut self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        m: &mut Meter,
    ) -> Result<()> {
        self.selected = self.stage(before, root, homes, m)?;
        self.slot = !self.slot;
        Ok(())
    }

    // Two slots per home. Neither rename displaces the selected bytes.
    pub fn stage(
        &self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        m: &mut Meter,
    ) -> Result<[u8; 32]> {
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
        m.peak_root_bytes = m.peak_root_bytes.max(bytes.len() as u64);
        m.peak_pair_bytes = m
            .peak_pair_bytes
            .max((bytes.len() + before.encode().len()) as u64);
        for home in homes {
            let (stage, inactive) = (home.join("stage"), self.path(home, false));
            if let Err(e) = fs::remove_file(&inactive)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err("retire inactive root");
            }
            let mut f = File::create_new(&stage).map_err(|_| "stage exists")?;
            f.write_all(&bytes).map_err(|_| "home write")?;
            f.sync_all().map_err(|_| "home sync")?;
            let read = fs::read(&stage).map_err(|_| "home readback")?;
            if read != bytes {
                return Err("home readback mismatch");
            }
            m.home_readback += read.len() as u64;
            fs::rename(&stage, &inactive).map_err(|_| "home rename")?;
            File::open(home)
                .and_then(|d| d.sync_all())
                .map_err(|_| "home dir sync")?;
            m.home_write += bytes.len() as u64;
        }
        Ok(digest(&bytes))
    }
}

#[derive(Default, Clone, Copy, Debug, serde::Serialize)]
pub struct Meter {
    pub startup_read: u64,
    pub route_bit_queries: u64,
    pub page_read_sectors: u64,
    pub capsule_read_sectors: u64,
    pub capsule_write: u64,
    pub capsule_write_calls: u64,
    pub page_write_sectors: u64,
    pub page_write_calls: u64,
    pub home_write: u64,
    pub home_readback: u64,
    pub region_rebuilds: u64,
    pub rebuild_input_bytes: u64,
    pub verify_read: u64,
    pub update_read: u64,
    pub cleanup_read: u64,
    pub retired_pages: u64,
    pub retired_bytes: u64,
    pub abandoned_pages: u64,
    pub abandoned_bytes: u64,
    pub counter_read: u64,
    pub counter_write: u64,
    pub peak_live_pages: u64,
    pub peak_root_bytes: u64,
    pub peak_pair_bytes: u64,
}
