//! Selected root, trusted local gate and position admission arithmetic.
use super::codec::{CAPSULE, Capsule, HOT, Id, SECTOR};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub type Result<T> = std::result::Result<T, &'static str>;
pub const ROOT_MAGIC: &[u8; 8] = b"QSLOT001";
const HEAD: usize = 8 + 32 + 8 + 8 + 2 + 1;
const LINK: usize = 57;

pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn seals(bytes: &[u8]) -> Vec<[u8; 32]> {
    bytes.chunks(SECTOR).map(digest).collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeafDesc {
    pub scope: u8,
    pub low: Id,
    pub page: u64,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub ids: [[u8; 16]; 2],
    pub through: u64,
    pub leaves: Vec<LeafDesc>,
    pub capsule_len: u64,
    pub seals: Vec<[u8; 32]>,
    pub tail: Vec<Capsule>,
}

impl Root {
    pub fn encode(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(HEAD + self.leaves.len() * LINK + self.tail.len() * CAPSULE);
        out.extend_from_slice(ROOT_MAGIC);
        for id in &self.ids {
            out.extend_from_slice(id);
        }
        out.extend_from_slice(&self.through.to_le_bytes());
        out.extend_from_slice(&self.capsule_len.to_le_bytes());
        out.extend_from_slice(
            &u16::try_from(self.leaves.len())
                .expect("bounded directory")
                .to_le_bytes(),
        );
        for leaf in &self.leaves {
            out.push(leaf.scope);
            out.extend_from_slice(&leaf.low);
            out.extend_from_slice(&leaf.page.to_le_bytes());
            out.extend_from_slice(&leaf.digest);
        }
        out.push(self.tail.len() as u8);
        for capsule in &self.tail {
            out.extend_from_slice(&capsule.encode());
        }
        out.extend_from_slice(self.seals.as_flattened());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() >= HEAD && &raw[..8] == ROOT_MAGIC, "bad root");
        let ids = [
            raw[8..24].try_into().unwrap(),
            raw[24..40].try_into().unwrap(),
        ];
        let through = u64::from_le_bytes(raw[40..48].try_into().unwrap());
        let capsule_len = u64::from_le_bytes(raw[48..56].try_into().unwrap());
        let sectors =
            usize::try_from(capsule_len.div_ceil(SECTOR as u64)).map_err(|_| "root size")?;
        let count = usize::from(u16::from_le_bytes(raw[56..58].try_into().unwrap()));
        let tail_at = count
            .checked_mul(LINK)
            .and_then(|n| 58usize.checked_add(n))
            .ok_or("root size")?;
        ensure!(raw.len() > tail_at, "root length");
        let tail_count = usize::from(raw[tail_at]);
        let expected = tail_at
            .checked_add(1)
            .and_then(|n| n.checked_add(tail_count.checked_mul(CAPSULE)?))
            .and_then(|n| n.checked_add(sectors.checked_mul(32)?))
            .ok_or("root size")?;
        ensure!(raw.len() == expected && tail_count <= HOT, "root length");
        let cold = through.checked_mul(CAPSULE as u64).ok_or("pos-wrap")?;
        ensure!(capsule_len == cold, "capsule length");
        let mut leaves = Vec::with_capacity(count);
        let mut at = 58;
        for _ in 0..count {
            ensure!(matches!(raw[at], 1 | 2), "root scope");
            leaves.push(LeafDesc {
                scope: raw[at],
                low: raw[at + 1..at + 17].try_into().unwrap(),
                page: u64::from_le_bytes(raw[at + 17..at + 25].try_into().unwrap()),
                digest: raw[at + 25..at + 57].try_into().unwrap(),
            });
            at += LINK;
        }
        ensure!(leaf_order(&leaves), "root leaf order");
        ensure!(raw[at] as usize == tail_count, "tail count");
        at += 1;
        let mut tail = Vec::with_capacity(tail_count);
        for i in 0..tail_count {
            let raw_capsule: [u8; CAPSULE] = raw[at..at + CAPSULE].try_into().unwrap();
            let capsule = Capsule::decode(&raw_capsule)?;
            let want = through.checked_add(i as u64 + 1).ok_or("pos-wrap")?;
            ensure!(capsule.position == want, "tail position");
            tail.push(capsule);
            at += CAPSULE;
        }
        Ok(Self {
            ids,
            through,
            leaves,
            capsule_len,
            seals: raw[at..].as_chunks::<32>().0.to_vec(),
            tail,
        })
    }

    pub fn coverage(&self) -> Result<u64> {
        self.through
            .checked_add(self.tail.len() as u64)
            .ok_or("pos-wrap")
    }

    pub fn with_tail(&self, capsule: Capsule) -> Result<Self> {
        let want = self.tail.len() as u64;
        let position = self.through.checked_add(want + 1).ok_or("pos-wrap")?;
        ensure!(capsule.position == position, "wrong tail position");
        ensure!(self.tail.len() < HOT, "hot tail full");
        let mut next = self.clone();
        next.tail.push(capsule);
        Ok(next)
    }

    pub fn replace_leaf(&self, index: usize, replacement: Vec<LeafDesc>) -> Result<Self> {
        let mut next = self.clone();
        next.leaves.splice(index..=index, replacement);
        ensure!(u16::try_from(next.leaves.len()).is_ok(), "directory full");
        ensure!(leaf_order(&next.leaves), "root leaf order");
        Ok(next)
    }
}

fn leaf_order(leaves: &[LeafDesc]) -> bool {
    !leaves
        .windows(2)
        .any(|pair| (pair[0].scope, pair[0].low) >= (pair[1].scope, pair[1].low))
}

pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let outstanding = cut.checked_sub(covered).ok_or("coverage beyond cut")?;
    let total = outstanding.checked_add(offer).ok_or("pos-wrap")?;
    if total <= 8 { Ok(total) } else { Err("ninth") }
}

pub fn capsule_offset(ordinal: u64) -> Result<u64> {
    let index = ordinal.checked_sub(1).ok_or("zero ordinal")?;
    let offset = index.checked_mul(CAPSULE as u64).ok_or("ord-wrap")?;
    offset.checked_add(CAPSULE as u64).ok_or("ord-wrap")?;
    Ok(offset)
}

#[derive(Clone, Copy, Debug)]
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

    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        self.policy = self.policy.checked_add(1).ok_or("policy wrap")?;
        self.allowed = allowed;
        Ok(())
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

    fn gate(&self, selected: [u8; 32], stale: &'static str) -> Result<()> {
        ensure!(self.allowed, "denied");
        ensure!(self.selected == selected, stale);
        Ok(())
    }
    pub fn check_bytes(&self, bytes: &[u8]) -> Result<()> {
        self.gate(digest(bytes), "stale")
    }
    pub fn current(&self, selected: &[u8; 32]) -> Result<()> {
        self.gate(*selected, "stale-root")
    }
    pub fn check_root(&self, root: &Root) -> Result<()> {
        self.gate(digest(&root.encode()), "stale")
    }
    pub fn publish(
        &mut self,
        before: &Root,
        root: &Root,
        homes: &[&Path; 2],
        meter: &mut Meter,
    ) -> Result<()> {
        self.check_root(before)?;
        ensure!(
            root.ids == before.ids
                && root.through >= before.through
                && root.coverage()? >= before.coverage()?,
            "wrong predecessor"
        );
        let bytes = root.encode();
        ensure!(Root::decode(&bytes)? == *root, "bad root");
        for home in homes {
            let stage = home.join("stage");
            let current = home.join("current");
            let mut file = File::create_new(&stage).map_err(|_| "stage exists")?;
            file.write_all(&bytes).map_err(|_| "home write")?;
            file.sync_all().map_err(|_| "home sync")?;
            let read = fs::read(&stage).map_err(|_| "home readback")?;
            ensure!(read == bytes, "home readback mismatch");
            meter.home_readback += read.len() as u64;
            fs::rename(&stage, &current).map_err(|_| "home rename")?;
            File::open(home)
                .and_then(|dir| dir.sync_all())
                .map_err(|_| "home dir sync")?;
            meter.home_write += bytes.len() as u64;
        }
        self.selected = digest(&bytes);
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, serde::Serialize)]
pub struct Meter {
    pub startup_read: u64,
    pub verify_read: u64,
    pub update_read: u64,
    pub leaf_read_sectors: u64,
    pub capsule_read_sectors: u64,
    pub straddle_reads: u64,
    pub home_write: u64,
    pub home_readback: u64,
    pub capsule_write: u64,
    pub capsule_write_calls: u64,
    pub leaf_write: u64,
    pub leaf_write_pages: u64,
    pub leaf_write_calls: u64,
    pub retired_pages: u64,
    pub retired_bytes: u64,
    pub abandoned_pages: u64,
    pub abandoned_bytes: u64,
    pub fault_write: u64,
}

impl Meter {
    pub fn read_bytes(&self) -> u64 {
        self.startup_read
            + self.verify_read
            + self.update_read
            + self.home_readback
            + self.leaf_read_sectors * 512
            + self.capsule_read_sectors * 512
    }
}

pub fn write_capsule_raw(cold: &Path, offset: u64, raw: &[u8], meter: &mut Meter) -> Result<()> {
    let path = cold.join("capsules.bin");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .map_err(|_| "miss-caps")?;
    file.write_all_at(raw, offset)
        .map_err(|_| "capsule write")?;
    file.sync_all().map_err(|_| "capsule sync")?;
    meter.capsule_write += raw.len() as u64;
    meter.capsule_write_calls += 1;
    Ok(())
}
