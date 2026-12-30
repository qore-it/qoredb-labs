//! Selection is supplied externally. The caller does not supply a
//! bucket, version ordinal, proof path or current permission.
use super::{
    fixture::Decision,
    geometry::{Layout, N, RECEIPT},
    packing::{self, Query, Receipt},
    sector::{self, Page, Reader, Seal},
};
use qoredb::{BranchVersion, StoreId};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

type Result<T> = std::result::Result<T, String>;

pub struct Root {
    pub layout: Layout,
    pub ids: [StoreId; 2],
    pub seeds: [u32; 2],
    pub seals: [Seal; N],
    pub tail: Option<Receipt>,
}

impl Root {
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = b"QFOLIO01".to_vec();
        b.extend([u8::from(self.layout.split), u8::from(self.layout.cyclic)]);
        b.extend([32, 20, 8, if self.tail.is_some() { 52 } else { 51 }]);
        for id in self.ids {
            b.extend(id.0);
        }
        for seed in self.seeds {
            b.extend(seed.to_le_bytes());
        }
        for seal in &self.seals {
            b.extend((seal.count as u64).to_le_bytes());
            b.extend(seal.digest);
        }
        if let Some(tail) = self.tail {
            b.extend(tail);
        }
        b
    }

    fn parse(b: &[u8]) -> Result<Self> {
        const BASE: usize = 54 + N * 40;
        if ![BASE, BASE + 128].contains(&b.len())
            || &b[..8] != b"QFOLIO01"
            || b[8] > 1
            || b[9] > 1
            || b[10..13] != [32, 20, 8]
            || b[13] != if b.len() == BASE { 51 } else { 52 }
        {
            return Err("invalid view".into());
        }
        let layout = Layout {
            split: b[8] != 0,
            cyclic: b[9] != 0,
        };
        let ids = std::array::from_fn(|i| StoreId(b[14 + 16 * i..30 + 16 * i].try_into().unwrap()));
        let seeds = std::array::from_fn(|i| {
            u32::from_le_bytes(b[46 + 4 * i..50 + 4 * i].try_into().unwrap())
        });
        let seals: [Seal; N] = std::array::from_fn(|z| {
            let i = 54 + 40 * z;
            Seal {
                count: u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) as usize,
                digest: b[i + 8..i + 40].try_into().unwrap(),
            }
        });
        if seals.iter().any(|s| s.count != layout.per_zone()) {
            return Err("wrong extent".into());
        }
        let tail = (b.len() != BASE).then(|| b[BASE..].try_into().unwrap());
        Ok(Self {
            layout,
            ids,
            seeds,
            seals,
            tail,
        })
    }

    pub fn publish(&self, homes: [&Path; 2]) -> usize {
        let b = self.bytes();
        for h in homes {
            let mut f = File::create_new(h.join("stage")).unwrap();
            f.write_all(&b).unwrap();
            f.sync_all().unwrap();
            assert_eq!(fs::read(h.join("stage")).unwrap(), b);
        }
        for h in homes {
            fs::rename(h.join("stage"), h.join("selected")).unwrap();
            File::open(h).unwrap().sync_all().unwrap();
            assert_eq!(fs::read(h.join("selected")).unwrap(), b);
        }
        2 * b.len()
    }
}

// In-process supply of a protected decision and a policy incarnation.
// Neither one can be advanced by the contents of a surviving file.
pub struct Gate {
    selected: [u8; 32],
    policy: u64,
    allowed: bool,
}

impl Gate {
    pub fn selected(root: &Root) -> Self {
        Self {
            selected: Sha256::digest(root.bytes()).into(),
            policy: 0,
            allowed: true,
        }
    }
    pub fn permit(&mut self, state: bool) {
        self.policy += 1;
        self.allowed = state;
    }
}

#[derive(Default, Serialize, Clone)]
pub struct Work {
    pub by_zone: [usize; N],
    pub reads: usize,
    pub selectors: usize,
    pub halves: usize,
    pub receipts: usize,
}

pub struct Home {
    root: Root,
    expected: [u8; 32],
    zones: [Option<Reader>; N],
    mask: u16,
    pub acquired: usize,
}

pub struct Private<'a, T> {
    installation: &'a Home,
    selected: [u8; 32],
    policy: u64,
    value: T,
}

impl Home {
    pub fn open(home: &Path, dir: &Path, mask: u16, gate: &Gate) -> Result<Self> {
        let b = fs::read(home.join("selected")).map_err(|e| e.to_string())?;
        if !gate.allowed || mask.count_ones() < 14 || Sha256::digest(&b)[..] != gate.selected {
            return Err("not current or insufficient coverage".into());
        }
        let root = Root::parse(&b)?;
        let mut zones = std::array::from_fn(|_| None);
        let mut acquired = b.len();
        for (z, slot) in zones.iter_mut().enumerate() {
            if mask & (1 << z) != 0 {
                *slot = Some(Reader::open(dir, z, &root.seals[z])?);
                acquired += root.seals[z].count * 512;
            }
        }
        Ok(Self {
            root,
            expected: gate.selected,
            zones,
            mask,
            acquired,
        })
    }

    fn check(&self, gate: &Gate) -> Result<()> {
        if !gate.allowed || self.expected != gate.selected {
            return Err("revoked or stale view".into());
        }
        Ok(())
    }

    pub fn finish<T>(&self, gate: &Gate, held: Private<'_, T>) -> Result<T> {
        self.check(gate)?;
        if !std::ptr::eq(self, held.installation)
            || held.selected != gate.selected
            || held.policy != gate.policy
        {
            return Err("expired operation".into());
        }
        for reader in self.zones.iter().flatten() {
            reader.live()?;
        }
        Ok(held.value)
    }

    fn address(&self, key: &str, retry: bool) -> usize {
        packing::bucket(
            key,
            self.root.seeds[usize::from(retry)],
            self.root.layout.buckets(retry),
        )
    }

    fn page(&self, id: usize, lane: usize, work: &mut Work) -> Result<Page> {
        self.root.layout.read(id, lane, self.mask, |zone, offset| {
            let reader = self.zones[zone].as_ref().ok_or("missing helper")?;
            let bytes = reader.read(offset)?;
            work.by_zone[zone] += 1;
            work.reads += 1;
            match lane {
                0 => work.selectors += 1,
                RECEIPT => work.receipts += 1,
                _ => work.halves += 1,
            }
            Ok(bytes)
        })
    }

    pub fn resolve(
        &self,
        g: &Gate,
        q: Query<'_>,
        w: &mut Work,
    ) -> Result<Private<'_, Option<BranchVersion>>> {
        self.check(g)?;
        if q.pin > if q.side { 20 } else { 32 } {
            return Err("uncovered pin".into());
        }
        let id = self.address(q.key, false);
        let target = packing::select(&self.page(id, 0, w)?, q)?;
        let value = if let Some(target) = target {
            let lo = target.slot * 2 + 1;
            let parts = [self.page(id, lo, w)?, self.page(id, lo + 1, w)?];
            Some(target.hydrate(self.root.ids, parts)?)
        } else {
            None
        };
        Ok(Private {
            installation: self,
            selected: g.selected,
            policy: g.policy,
            value,
        })
    }

    pub fn receipt(
        &self,
        g: &Gate,
        side: bool,
        key: &str,
        w: &mut Work,
    ) -> Result<Private<'_, Option<(u64, Decision)>>> {
        self.check(g)?;
        let mut value = None;
        if let Some(b) = &self.root.tail {
            value = packing::decision(b, side, key, self.root.ids[0], true)?;
        }
        let raw = self.page(self.address(key, true), RECEIPT, w)?;
        for b in raw.as_chunks::<128>().0 {
            if let Some(row) = packing::decision(b, side, key, self.root.ids[0], false)?
                && value.replace(row).is_some()
            {
                return Err("duplicate request identity".into());
            }
        }
        Ok(Private {
            installation: self,
            selected: g.selected,
            policy: g.policy,
            value,
        })
    }
}

pub fn write(dir: &Path, files: &[Vec<Page>; N]) -> [Seal; N] {
    std::array::from_fn(|z| sector::write(dir, z, &files[z]))
}
