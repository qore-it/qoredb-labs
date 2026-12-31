//! Fixed Tenon values, canonical pivot/residual files and route metadata.
use super::codec::Capsule;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Name = [u8; 16];
pub type Suffix = [u8; 12];

pub const B: usize = 8;
pub const D: usize = 2;
pub const RES: usize = B - 1;
pub const FRONT: usize = 8;
pub const MAX_LEAVES: usize = 64;
pub const MAX_GROUP: usize = 8;
pub const ANSWER: usize = 96;
pub const PIVOT_BYTES: usize = 64;
pub const RES_HEADER: usize = 32;
pub const SLOT_BYTES: usize = 20;
pub const RES_MAX: usize = RES_HEADER + RES * SLOT_BYTES;
pub const PIVOT_MAGIC: &[u8; 8] = b"QTENPIV1";
pub const RES_MAGIC: &[u8; 8] = b"QTENRES1";

pub fn need(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error) }
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Prefix {
    pub scope: u8,
    pub high: u32,
}

impl Prefix {
    pub fn of(scope: u8, name: &Name) -> Self {
        Self {
            scope,
            high: u32::from_be_bytes(name[..4].try_into().unwrap()),
        }
    }
    pub fn suffix(name: &Name) -> Suffix {
        name[4..].try_into().unwrap()
    }
    pub fn split(self, suffix: Suffix) -> Name {
        let mut name = [0u8; 16];
        name[..4].copy_from_slice(&self.high.to_be_bytes());
        name[4..].copy_from_slice(&suffix);
        name
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Answer {
    pub name: Name,
    pub scope: u8,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
}

impl Answer {
    pub fn from_capsule(c: &Capsule) -> Result<Self> {
        need(matches!(c.scope, 1 | 2), "scope")?;
        need(c.conflict[0] <= 2, "conflict")?;
        Ok(Self {
            name: c.name,
            scope: c.scope,
            intent: c.intent,
            origin: c.origin,
            events: c.events,
            conflict: c.conflict,
        })
    }
    pub fn encode(self) -> [u8; ANSWER] {
        let mut out = [0u8; ANSWER];
        out[..16].copy_from_slice(&self.name);
        let r = &mut out[16..];
        r[0] = self.scope;
        r[1..33].copy_from_slice(&self.intent);
        r[33..73].copy_from_slice(&self.origin);
        r[73..75].copy_from_slice(&self.events.to_le_bytes());
        r[75..80].copy_from_slice(&self.conflict);
        out
    }
    pub fn decode(raw: &[u8; ANSWER]) -> Result<Self> {
        let name: Name = raw[..16].try_into().unwrap();
        let r = &raw[16..];
        need(matches!(r[0], 1 | 2), "tape-scope")?;
        need(r[75] <= 2, "tape-conflict")?;
        Ok(Self {
            name,
            scope: r[0],
            intent: r[1..33].try_into().unwrap(),
            origin: r[33..73].try_into().unwrap(),
            events: u16::from_le_bytes(r[73..75].try_into().unwrap()),
            conflict: r[75..80].try_into().unwrap(),
        })
    }
    pub fn capsule(self, position: u64) -> Capsule {
        Capsule {
            scope: self.scope,
            name: self.name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.conflict,
        }
    }
}

pub fn tape_seal(ordinal: u64, record: &[u8; ANSWER]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"tenon-tape-cell");
    h.update(ordinal.to_le_bytes());
    h.update(record);
    h.finalize().into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Slot {
    pub suffix: Suffix,
    pub ordinal: u64,
}

impl Slot {
    pub fn validate(self) -> Result<()> {
        need(self.ordinal != 0, "zero-ordinal")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pivot {
    pub suffix: Suffix,
    pub ordinal: u64,
}

impl Pivot {
    pub fn validate(self) -> Result<()> {
        need(self.ordinal != 0, "zero-ordinal")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Leaf {
    pub id: u16,
    pub pivot: Pivot,
    pub residuals: [Option<Slot>; RES],
}

impl Leaf {
    pub fn new(id: u16, pivot: Pivot) -> Self {
        Self {
            id,
            pivot,
            residuals: [None; RES],
        }
    }
    pub fn count(&self) -> usize {
        1 + self.residual_count() as usize
    }
    pub fn residual_count(&self) -> u8 {
        self.residuals.iter().flatten().count() as u8
    }
    pub fn validate(&self) -> Result<()> {
        need(self.id != 0, "leaf-id")?;
        self.pivot.validate()?;
        let mut seen = BTreeSet::new();
        seen.insert(self.pivot.suffix);
        let mut hole = false;
        for entry in &self.residuals {
            match entry {
                None => hole = true,
                Some(slot) => {
                    need(!hole, "residual-pack")?;
                    slot.validate()?;
                    need(slot.suffix > self.pivot.suffix, "misplaced-boundary")?;
                    need(seen.insert(slot.suffix), "duplicate-member")?;
                }
            }
        }
        need(self.count() <= B, "leaf-count")
    }
    pub fn diff(old: Option<&Leaf>, new: &Leaf) -> (u64, u64) {
        let pivots = u64::from(old.is_none_or(|o| o.pivot != new.pivot));
        let residuals = match old {
            None => u64::from(new.residual_count()),
            Some(o) => (0..RES)
                .filter(|&i| o.residuals[i] != new.residuals[i])
                .count() as u64,
        };
        (pivots, residuals)
    }
}

pub fn validate_interval(leaf: &Leaf, next_cut: Option<Suffix>) -> Result<()> {
    leaf.validate()?;
    if let Some(next) = next_cut {
        need(leaf.pivot.suffix < next, "leaf-order")?;
        for slot in leaf.residuals.iter().flatten() {
            need(slot.suffix < next, "wrong-cut")?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PivotFile {
    pub scope: u8,
    pub high: u32,
    pub id: u16,
    pub generation: u64,
    pub pivot: Pivot,
}

impl PivotFile {
    pub fn encode(&self) -> [u8; PIVOT_BYTES] {
        let mut out = [0u8; PIVOT_BYTES];
        out[..8].copy_from_slice(PIVOT_MAGIC);
        out[8] = self.scope;
        out[9..13].copy_from_slice(&self.high.to_be_bytes());
        out[13..15].copy_from_slice(&self.id.to_le_bytes());
        out[16..24].copy_from_slice(&self.generation.to_le_bytes());
        out[24..36].copy_from_slice(&self.pivot.suffix);
        out[36..44].copy_from_slice(&self.pivot.ordinal.to_le_bytes());
        out
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == PIVOT_BYTES, "pivot-length")?;
        need(&raw[..8] == PIVOT_MAGIC, "pivot-magic")?;
        need(
            raw[15] == 0 && raw[44..].iter().all(|&b| b == 0),
            "pivot-padding",
        )?;
        let file = Self {
            scope: raw[8],
            high: u32::from_be_bytes(raw[9..13].try_into().unwrap()),
            id: u16::from_le_bytes(raw[13..15].try_into().unwrap()),
            generation: u64::from_le_bytes(raw[16..24].try_into().unwrap()),
            pivot: Pivot {
                suffix: raw[24..36].try_into().unwrap(),
                ordinal: u64::from_le_bytes(raw[36..44].try_into().unwrap()),
            },
        };
        need(matches!(file.scope, 1 | 2) && file.id != 0, "pivot-header")?;
        need(file.generation != 0, "pivot-generation")?;
        file.pivot.validate()?;
        Ok(file)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResidualFile {
    pub scope: u8,
    pub high: u32,
    pub id: u16,
    pub generation: u64,
    pub slots: Vec<Slot>,
}

impl ResidualFile {
    pub fn encode(&self) -> Result<Vec<u8>> {
        need((1..=RES).contains(&self.slots.len()), "residual-count")?;
        let mut out = vec![0u8; RES_HEADER + self.slots.len() * SLOT_BYTES];
        out[..8].copy_from_slice(RES_MAGIC);
        out[8] = self.scope;
        out[9..13].copy_from_slice(&self.high.to_be_bytes());
        out[13..15].copy_from_slice(&self.id.to_le_bytes());
        out[15] = self.slots.len() as u8;
        out[16..24].copy_from_slice(&self.generation.to_le_bytes());
        let mut seen = BTreeSet::new();
        for (i, slot) in self.slots.iter().enumerate() {
            slot.validate()?;
            need(seen.insert(slot.suffix), "duplicate-member")?;
            let at = RES_HEADER + i * SLOT_BYTES;
            out[at..at + 12].copy_from_slice(&slot.suffix);
            out[at + 12..at + 20].copy_from_slice(&slot.ordinal.to_le_bytes());
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(
            raw.len() >= RES_HEADER + SLOT_BYTES && raw.len() <= RES_MAX,
            "residual-length",
        )?;
        need(&raw[..8] == RES_MAGIC, "residual-magic")?;
        need(raw[24..32].iter().all(|&b| b == 0), "residual-padding")?;
        let count = usize::from(raw[15]);
        need(
            (1..=RES).contains(&count) && raw.len() == RES_HEADER + count * SLOT_BYTES,
            "residual-length",
        )?;
        let file = Self {
            scope: raw[8],
            high: u32::from_be_bytes(raw[9..13].try_into().unwrap()),
            id: u16::from_le_bytes(raw[13..15].try_into().unwrap()),
            generation: u64::from_le_bytes(raw[16..24].try_into().unwrap()),
            slots: (0..count)
                .map(|i| {
                    let at = RES_HEADER + i * SLOT_BYTES;
                    Slot {
                        suffix: raw[at..at + 12].try_into().unwrap(),
                        ordinal: u64::from_le_bytes(raw[at + 12..at + 20].try_into().unwrap()),
                    }
                })
                .collect(),
        };
        need(
            matches!(file.scope, 1 | 2) && file.id != 0,
            "residual-header",
        )?;
        need(file.generation != 0, "residual-generation")?;
        let mut seen = BTreeSet::new();
        for slot in &file.slots {
            slot.validate()?;
            need(seen.insert(slot.suffix), "duplicate-member")?;
        }
        Ok(file)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    Pivot,
    Residual,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilePin {
    pub generation: u64,
    pub name: String,
    pub digest: [u8; 32],
    pub bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PinnedFile {
    pub kind: FileKind,
    pub leaf: u16,
    pub pin: FilePin,
}

pub fn pin_bytes(pin: &FilePin) -> u64 {
    8 + pin.name.len() as u64 + 32 + 8
}

pub fn pivot_name(prefix: Prefix, id: u16, generation: u64) -> String {
    format!(
        "p-{}-{:08x}-{:04x}-{:016x}.bin",
        prefix.scope, prefix.high, id, generation
    )
}

pub fn residual_name(prefix: Prefix, id: u16, generation: u64) -> String {
    format!(
        "r-{}-{:08x}-{:04x}-{:016x}.bin",
        prefix.scope, prefix.high, id, generation
    )
}

pub fn make_pin(kind: FileKind, prefix: Prefix, id: u16, generation: u64, raw: &[u8]) -> FilePin {
    let name = match kind {
        FileKind::Pivot => pivot_name(prefix, id, generation),
        FileKind::Residual => residual_name(prefix, id, generation),
    };
    FilePin {
        generation,
        name,
        digest: sha256(raw),
        bytes: raw.len() as u64,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeafPin {
    pub id: u16,
    pub pivot: Pivot,
    pub residual_count: u8,
    pub pivot_pin: FilePin,
    pub residual_pin: Option<FilePin>,
}

impl LeafPin {
    pub fn count(&self) -> u8 {
        self.residual_count + 1
    }
    pub fn cut(&self) -> Suffix {
        self.pivot.suffix
    }
}

pub fn validate_route(prefix: Prefix, route: &[LeafPin]) -> Result<()> {
    need(!route.is_empty() && route.len() <= MAX_LEAVES, "leaf cap")?;
    let mut ids = BTreeSet::new();
    let mut cuts = Vec::with_capacity(route.len());
    for leaf in route {
        need(
            leaf.id != 0 && usize::from(leaf.id) <= MAX_LEAVES && ids.insert(leaf.id),
            "leaf-id",
        )?;
        leaf.pivot.validate()?;
        need(leaf.residual_count <= RES as u8, "residual-count")?;
        need(leaf.pivot_pin.bytes == PIVOT_BYTES as u64, "pivot-length")?;
        need(
            leaf.pivot_pin.name == pivot_name(prefix, leaf.id, leaf.pivot_pin.generation),
            "pivot-name",
        )?;
        match &leaf.residual_pin {
            None => need(leaf.residual_count == 0, "residual-pin")?,
            Some(pin) => {
                need(leaf.residual_count > 0, "residual-pin")?;
                need(
                    pin.bytes
                        == (RES_HEADER + usize::from(leaf.residual_count) * SLOT_BYTES) as u64,
                    "residual-length",
                )?;
                need(
                    pin.name == residual_name(prefix, leaf.id, pin.generation),
                    "residual-name",
                )?;
            }
        }
        cuts.push(leaf.pivot.suffix);
    }
    need(cuts.windows(2).all(|w| w[0] < w[1]), "leaf-order")
}

pub fn route_index(cuts: &[Suffix], suffix: Suffix) -> Result<usize> {
    need(!cuts.is_empty(), "empty-cuts")?;
    Ok(cuts.partition_point(|cut| *cut <= suffix).saturating_sub(1))
}
