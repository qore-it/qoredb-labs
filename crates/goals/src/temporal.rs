//! Generated dual-time cuts and a direct, layout-independent reference.
pub mod compact;
pub mod index;
pub mod pages;
pub mod reader;
use crate::{
    edge::{Grant, VIEWS, digest},
    select_space::{Segment, solve},
};
use serde::{Deserialize, Serialize};

pub const KEYS: usize = 16;
pub const BANDS: usize = 4;
pub const STARS: usize = KEYS * BANDS;
pub const SHAPES: [&str; 6] = ["Clock", "Shuffle", "Reverse", "Corrections", "Ties", "Gaps"];
pub const LAYOUTS: [&str; 4] = ["Flat", "Log", "Switch", "Formula"];
pub const PAGE: usize = 4096;
pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fact {
    pub key: u32,
    pub version: u64,
    pub effective: i64,
    pub position: u16,
    pub band: u8,
    pub deleted: bool,
    pub predecessor: u64,
}

impl Fact {
    pub fn wire(self) -> [u8; 32] {
        let mut raw = [0; 32];
        raw[..4].copy_from_slice(&self.key.to_le_bytes());
        raw[4..12].copy_from_slice(&self.version.to_le_bytes());
        raw[12..20].copy_from_slice(&self.effective.to_le_bytes());
        raw[20..22].copy_from_slice(&self.position.to_le_bytes());
        raw[22] = self.band;
        raw[23] = u8::from(self.deleted);
        raw[24..].copy_from_slice(&self.predecessor.to_le_bytes());
        raw
    }
    pub fn parse(b: &[u8]) -> Result<Self> {
        if b.len() != 32 || b[23] > 1 || b[22] >= 4 {
            return Err("bad temporal descriptor".into());
        }
        let item = Self {
            key: u32::from_le_bytes(b[..4].try_into().unwrap()),
            version: u64::from_le_bytes(b[4..12].try_into().unwrap()),
            effective: i64::from_le_bytes(b[12..20].try_into().unwrap()),
            position: u16::from_le_bytes(b[20..22].try_into().unwrap()),
            band: b[22],
            deleted: b[23] == 1,
            predecessor: u64::from_le_bytes(b[24..].try_into().unwrap()),
        };
        if !(1..=18).contains(&item.position)
            || (item.band == 0) != (item.position <= 9)
            || item.version == 0
        {
            return Err("invalid fork position".into());
        }
        Ok(item)
    }
    pub fn slot(self) -> usize {
        (self.position as usize - 1) % VIEWS
    }
    pub fn visible(self, branch: u8, cut: u16) -> bool {
        self.position <= cut && (self.band == 0 || self.band == branch + 1)
    }
}

pub fn label(shape: &str, key: usize) -> u32 {
    if matches!(shape, "Gaps" | "Shuffle") {
        (key * key + 3 * key + 7) as u32
    } else {
        key as u32 + 1
    }
}

pub fn effective(shape: &str, k: usize, b: usize, p: usize) -> i64 {
    match shape {
        "Clock" | "Shuffle" => (3 * p) as i64,
        "Reverse" => (60 - 3 * p) as i64,
        "Ties" => (5 * ((p + 2 * k + b) % 5)) as i64,
        _ if k == 0 && p <= 9 => (30 + p) as i64,
        _ if k == 0 && p == 10 => (2 + b) as i64,
        _ => ((17 * p + 11 * k + 7 * b) % 59) as i64,
    }
}

pub fn number(shape: &str, k: usize, band: usize, slot: usize) -> u64 {
    let id = [k as u8, band as u8, slot as u8];
    let hash = digest(b"opaque-id", &[shape.as_bytes(), &id]);
    u64::from_le_bytes(hash[..8].try_into().unwrap()) & i64::MAX as u64
}

pub fn ordinal(shape: &str, layout: &str, k: usize, band: usize) -> usize {
    let n = if layout == "Log" {
        band * KEYS + k
    } else {
        k * BANDS + band
    };
    if shape == "Shuffle" {
        (n * 37 + 19) % STARS
    } else {
        n
    }
}

pub fn original(shape: &str) -> Vec<Fact> {
    let mut out = Vec::with_capacity(STARS * VIEWS);
    for band in 0..BANDS {
        for slot in 0..VIEWS {
            for k in 0..KEYS {
                let position = slot + 1 + 9 * usize::from(band != 0);
                let predecessor = if slot != 0 {
                    number(shape, k, band, slot - 1)
                } else if band == 0 {
                    0
                } else {
                    number(shape, k, 0, 8)
                };
                out.push(Fact {
                    key: label(shape, k),
                    version: number(shape, k, band, slot),
                    effective: effective(shape, k, band.saturating_sub(1), position),
                    position: position as u16,
                    band: band as u8,
                    deleted: shape == "Gaps" && (12..15).contains(&position),
                    predecessor,
                });
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Choice {
    Effective(i64),
    Recorded(u16),
    Latest,
    Oldest,
    Exact(u64),
}

pub fn reference(facts: &[Fact], key: u32, branch: u8, cut: u16, choice: Choice) -> Option<Fact> {
    let mut visible = facts
        .iter()
        .copied()
        .filter(|v| v.key == key && v.visible(branch, cut));
    match choice {
        Choice::Effective(t) => visible
            .filter(|v| v.effective <= t)
            .max_by_key(|v| (v.effective, v.position)),
        Choice::Recorded(t) => visible
            .filter(|v| v.position <= t)
            .max_by_key(|v| v.position),
        Choice::Latest => visible.max_by_key(|v| v.position),
        Choice::Oldest => visible.min_by_key(|v| v.position),
        Choice::Exact(id) => visible.find(|v| v.version == id),
    }
}

pub fn switches(facts: &[Fact], k: usize, b: usize) -> Result<Vec<Segment>> {
    if facts.len() != STARS * VIEWS || k >= KEYS || b >= 3 {
        return Err("incomplete or invalid switch history".into());
    }
    let stamps = |band: usize| {
        (0..VIEWS)
            .map(|i| facts[(band * VIEWS + i) * KEYS + k].effective)
            .collect::<Vec<_>>()
    };
    solve(&stamps(0), &stamps(b + 1)).map_err(|e| e.to_string())
}

pub fn source(shape: &str, key: usize, band: usize) -> Result<crate::edge::family::Family> {
    let offset = SHAPES
        .iter()
        .position(|&s| s == shape)
        .ok_or("unknown source")?;
    crate::edge::family::Family::seeded("One", (23 + offset * STARS + key * BANDS + band) as u64)
}

pub fn context(branch: u8) -> Grant {
    let mut grant = Grant::fixture(0, 0);
    grant.branch = branch.into();
    grant.object = 24;
    grant
}
