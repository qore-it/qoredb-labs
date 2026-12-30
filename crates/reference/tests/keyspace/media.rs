//! One stripe consists of three (possibly padded) immutable pages.
//! Preserve Folio's four-site rotation but write only this stripe.
use super::{
    geometry::{self, Layout, RECEIPT},
    sector::Page,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const LAYOUT: Layout = Layout {
    split: true,
    cyclic: true,
};
pub const STRIPE: u64 = 7 * 512;
pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn bucket(stripe: u64) -> usize {
    (stripe % 16) as usize * 3
}
fn sites(stripe: u64) -> [usize; 4] {
    geometry::line(4, (stripe % 16) as usize / 4)
}

// Folio lays four parity rotations back to back in each area. A
// data vertex carries two sectors; the parity vertex carries one.
fn span(stripe: u64, zone: usize) -> (usize, usize) {
    let parity = (stripe % 4) as usize;
    let v = zone % 4;
    (
        2 * parity - usize::from(v < parity),
        if v == parity { 1 } else { 2 },
    )
}

fn image(stripe: u64, pages: &[Page]) -> [(usize, Vec<u8>); 4] {
    let start = bucket(stripe);
    let mut plane = vec![[0; 512]; LAYOUT.buckets(true)];
    plane[start..start + pages.len()].copy_from_slice(pages);
    let encoded = LAYOUT.encode_receipts(&plane);
    sites(stripe).map(|zone| {
        let (at, n) = span(stripe, zone);
        (zone, encoded[zone][at..at + n].as_flattened().to_vec())
    })
}

pub fn role(dir: &Path, stripe: u64, zone: usize) -> PathBuf {
    dir.join(format!("s{stripe}-{zone}"))
}

#[derive(Default)]
pub struct Meter {
    pub next: u64,
    pub writes: u64,
    pub readback: u64,
    pub fetched: u64,
    pub collected: u64,
    pub peak: u64,
}

impl Meter {
    pub fn reserve(&mut self, pages: usize, limit: u64) -> Result<u64> {
        let base = self.next;
        let end = base
            .checked_add((pages as u64).div_ceil(3) * 3)
            .ok_or("address overflow")?;
        if end > limit {
            return Err("address limit");
        }
        self.next = end;
        Ok(base)
    }
    pub fn write(&mut self, dir: &Path, start: u64, pages: &[Page]) {
        for (i, triple) in pages.chunks(3).enumerate() {
            let stripe = start / 3 + i as u64;
            for (zone, raw) in image(stripe, triple) {
                let mut f = File::create_new(role(dir, stripe, zone)).unwrap();
                f.write_all(&raw).unwrap();
                f.sync_all().unwrap();
                self.writes += raw.len() as u64;
            }
        }
        self.peak = self.peak.max(self.writes - self.collected);
        File::open(dir).unwrap().sync_all().unwrap();
    }

    pub fn check(&mut self, dir: &Path, start: u64, pages: &[Page]) -> Result<()> {
        for (i, triple) in pages.chunks(3).enumerate() {
            let stripe = start / 3 + i as u64;
            for (zone, expected) in image(stripe, triple) {
                let got = fs::read(role(dir, stripe, zone)).map_err(|_| "lost role")?;
                self.readback += got.len() as u64;
                if got != expected {
                    return Err("bad stripe");
                }
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, dir: &Path, stripe: u64) {
        for zone in sites(stripe) {
            fs::remove_file(role(dir, stripe, zone)).unwrap();
        }
        self.collected += STRIPE;
    }
}

pub struct Device<'a> {
    pub dir: &'a Path,
    pub mask: u16,
    pub reads: u64,
    pub touched: Vec<Guard>,
}
pub struct Guard(PathBuf, (u64, u64, i64, i64));
fn stamp(m: fs::Metadata) -> (u64, u64, i64, i64) {
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}
impl Guard {
    pub fn live(&self) -> bool {
        fs::symlink_metadata(&self.0).is_ok_and(|m| stamp(m) == self.1)
    }
}
impl Device<'_> {
    pub fn read(&mut self, address: u64, hash: [u8; 32]) -> Result<Page> {
        let stripe = address / 3;
        let index = bucket(stripe) + (address % 3) as usize;
        let page = LAYOUT
            .read(index, RECEIPT, self.mask, |zone, off| {
                assert_ne!(self.mask & (1 << zone), 0);
                let (base, n) = span(stripe, zone);
                let offset = off - LAYOUT.receipt_base() - base;
                assert!(offset < n);
                let path = role(self.dir, stripe, zone);
                let f = File::open(&path).map_err(|e| e.to_string())?;
                self.touched
                    .push(Guard(path, stamp(f.metadata().map_err(|e| e.to_string())?)));
                let mut bytes = [0; 512];
                f.read_exact_at(&mut bytes, (offset * 512) as u64)
                    .map_err(|e| e.to_string())?;
                self.reads += 1;
                Ok(bytes)
            })
            .map_err(|_| "incomplete coverage")?;
        if digest(&page) != hash {
            return Err("corrupt page");
        }
        Ok(page)
    }
}
