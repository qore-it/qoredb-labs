//! Fixed Spool values, Heddle tile layouts and the scoped owner model.
use super::codec::Capsule;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Name = [u8; 16];
pub type Suffix = [u8; 12];

pub const B: usize = 8;
pub const D: usize = 2;
pub const TILE_SLOTS: usize = 4;
pub const ANSWER: usize = 96;
pub const HEADER: usize = 32;
pub const DESC: usize = 16;
pub const NARROW_TILE: usize = 72;
pub const WIDE_TILE: usize = 80;
pub const NARROW_LINES: usize = 9;
pub const WIDE_LINES: usize = 10;
pub const MAX_LEAVES: usize = 64;
pub const FRONT: usize = 8;
pub const NARROW_MAX_ORD: u64 = (1u64 << 48) - 1;
pub const MAGIC: &[u8; 8] = b"QSPOOL01";

pub fn need(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error) }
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
    h.update(b"spool-tape-cell");
    h.update(ordinal.to_le_bytes());
    h.update(record);
    h.finalize().into()
}

pub fn ordinal_limit(width: u8) -> u64 {
    if width == 0 { NARROW_MAX_ORD } else { u64::MAX }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Slot {
    pub suffix: Suffix,
    pub ordinal: u64,
}

impl Slot {
    pub fn validate(self, width: u8) -> Result<()> {
        need(self.ordinal != 0, "zero-ordinal")?;
        need(self.ordinal <= ordinal_limit(width), "ordinal-width")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Leaf {
    pub id: u16,
    pub slots: [Option<Slot>; B],
}

impl Leaf {
    pub fn empty(id: u16) -> Self {
        Self {
            id,
            slots: [None; B],
        }
    }
    pub fn mask(&self) -> u8 {
        self.slots
            .iter()
            .enumerate()
            .fold(0, |m, (i, s)| m | (u8::from(s.is_some()) << i))
    }
    pub fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }
    pub fn cut(&self) -> Result<Suffix> {
        self.slots
            .iter()
            .flatten()
            .map(|s| s.suffix)
            .min()
            .ok_or("empty leaf")
    }
    pub fn validate(&self, width: u8) -> Result<()> {
        need(self.id != 0, "leaf-id")?;
        need((1..=B).contains(&self.count()), "leaf-count")?;
        for slot in self.slots.iter().flatten() {
            slot.validate(width)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Owner {
    pub scope: u8,
    pub high: u32,
    pub width: u8,
    pub generation: u64,
    pub next_leaf: u16,
    pub leaves: Vec<Leaf>,
}

impl Owner {
    pub fn prefix(&self) -> Prefix {
        Prefix {
            scope: self.scope,
            high: self.high,
        }
    }
    pub fn cuts(&self) -> Result<Vec<Suffix>> {
        self.leaves.iter().map(Leaf::cut).collect()
    }
    pub fn validate(&self) -> Result<()> {
        need(
            matches!(self.scope, 1 | 2) && self.width <= 1,
            "owner-header",
        )?;
        need(self.generation != 0, "owner-generation")?;
        need(
            !self.leaves.is_empty() && self.leaves.len() <= MAX_LEAVES,
            "leaf cap",
        )?;
        let (mut ids, mut suffixes) = (BTreeSet::new(), BTreeSet::new());
        for leaf in &self.leaves {
            leaf.validate(self.width)?;
            need(ids.insert(leaf.id), "leaf id")?;
            for slot in leaf.slots.iter().flatten() {
                need(suffixes.insert(slot.suffix), "duplicate suffix")?;
            }
        }
        let max_id = self.leaves.iter().map(|l| l.id).max().unwrap_or(0);
        need(
            usize::from(max_id) == self.leaves.len()
                && max_id.checked_add(1) == Some(self.next_leaf),
            "leaf allocator",
        )?;
        let cuts = self.cuts()?;
        need(cuts.windows(2).all(|w| w[0] < w[1]), "leaf order")?;
        for (idx, leaf) in self.leaves.iter().enumerate() {
            for slot in leaf.slots.iter().flatten() {
                need(route_index(&cuts, slot.suffix)? == idx, "wrong-cut")?;
            }
        }
        Ok(())
    }
    pub fn slots_count(&self) -> usize {
        self.leaves.iter().map(Leaf::count).sum()
    }
}

pub fn route_index(cuts: &[Suffix], suffix: Suffix) -> Result<usize> {
    need(!cuts.is_empty(), "empty cuts")?;
    Ok(cuts.partition_point(|cut| *cut <= suffix).saturating_sub(1))
}

pub fn lines_for(width: u8) -> usize {
    if width == 0 { NARROW_LINES } else { WIDE_LINES }
}

pub fn tile_bytes(width: u8) -> usize {
    lines_for(width) * 8
}

pub fn name_line_set(width: u8) -> &'static [usize] {
    if width == 0 {
        &[0, 1, 2, 3, 4, 5, 6]
    } else {
        &[0, 1, 2, 3, 4, 5]
    }
}

pub fn slot_line_set(width: u8, local: usize) -> &'static [usize] {
    if width == 0 {
        match local {
            0 => &[0, 4, 7],
            1 => &[1, 4, 8],
            2 => &[2, 5, 7],
            _ => &[3, 6, 8],
        }
    } else {
        match local {
            0 => &[0, 1, 6],
            1 => &[1, 2, 7],
            2 => &[3, 4, 8],
            _ => &[4, 5, 9],
        }
    }
}

fn narrow_suffix(local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> Suffix {
    let mut s = [0u8; 12];
    s[..8].copy_from_slice(&lines[local]);
    let tail: &[u8] = match local {
        0 => &lines[4][..4],
        1 => &lines[4][4..],
        2 => &lines[5][..4],
        _ => &lines[6][..4],
    };
    s[8..].copy_from_slice(tail);
    s
}

fn narrow_ordinal(local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> u64 {
    let mut raw = [0u8; 8];
    match local {
        0 => raw[..6].copy_from_slice(&lines[7][..6]),
        1 => raw[..6].copy_from_slice(&lines[8][..6]),
        2 => {
            raw[..4].copy_from_slice(&lines[5][4..]);
            raw[4..6].copy_from_slice(&lines[7][6..]);
        }
        _ => {
            raw[..4].copy_from_slice(&lines[6][4..]);
            raw[4..6].copy_from_slice(&lines[8][6..]);
        }
    }
    u64::from_le_bytes(raw)
}

fn wide_suffix(local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> Suffix {
    let mut all = [0u8; 48];
    for i in 0..6 {
        all[i * 8..(i + 1) * 8].copy_from_slice(&lines[i]);
    }
    all[local * 12..(local + 1) * 12].try_into().unwrap()
}

fn wide_ordinal(local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> u64 {
    u64::from_le_bytes(lines[6 + local])
}

pub fn slot_suffix(width: u8, local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> Suffix {
    if width == 0 {
        narrow_suffix(local, lines)
    } else {
        wide_suffix(local, lines)
    }
}

pub fn slot_ordinal(width: u8, local: usize, lines: &[[u8; 8]; WIDE_LINES]) -> u64 {
    if width == 0 {
        narrow_ordinal(local, lines)
    } else {
        wide_ordinal(local, lines)
    }
}

fn narrow_encode(slots: &[Option<Slot>; TILE_SLOTS]) -> [u8; NARROW_TILE] {
    let mut lines = [[0u8; 8]; NARROW_LINES];
    for local in 0..TILE_SLOTS {
        let Some(slot) = slots[local] else { continue };
        let ord = slot.ordinal.to_le_bytes();
        lines[local].copy_from_slice(&slot.suffix[..8]);
        match local {
            0 => {
                lines[4][..4].copy_from_slice(&slot.suffix[8..]);
                lines[7][..6].copy_from_slice(&ord[..6]);
            }
            1 => {
                lines[4][4..].copy_from_slice(&slot.suffix[8..]);
                lines[8][..6].copy_from_slice(&ord[..6]);
            }
            2 => {
                lines[5][..4].copy_from_slice(&slot.suffix[8..]);
                lines[5][4..].copy_from_slice(&ord[..4]);
                lines[7][6..].copy_from_slice(&ord[4..6]);
            }
            _ => {
                lines[6][..4].copy_from_slice(&slot.suffix[8..]);
                lines[6][4..].copy_from_slice(&ord[..4]);
                lines[8][6..].copy_from_slice(&ord[4..6]);
            }
        }
    }
    let mut out = [0u8; NARROW_TILE];
    for (i, line) in lines.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(line);
    }
    out
}

fn decode_lines(raw: &[u8], count: usize) -> [[u8; 8]; WIDE_LINES] {
    let mut lines = [[0u8; 8]; WIDE_LINES];
    for i in 0..count {
        lines[i].copy_from_slice(&raw[i * 8..(i + 1) * 8]);
    }
    lines
}

pub fn encode_tile(width: u8, slots: &[Option<Slot>; TILE_SLOTS]) -> Vec<u8> {
    if width == 0 {
        return narrow_encode(slots).to_vec();
    }
    let mut out = vec![0u8; WIDE_TILE];
    for local in 0..TILE_SLOTS {
        let Some(slot) = slots[local] else { continue };
        out[local * 12..(local + 1) * 12].copy_from_slice(&slot.suffix);
        out[48 + local * 8..48 + (local + 1) * 8].copy_from_slice(&slot.ordinal.to_le_bytes());
    }
    out
}

pub fn decode_tile(width: u8, raw: &[u8], mask: u8) -> Result<[Option<Slot>; TILE_SLOTS]> {
    let lines = decode_lines(raw, lines_for(width));
    let mut slots = [None; TILE_SLOTS];
    for (local, out) in slots.iter_mut().enumerate() {
        if mask & (1 << local) == 0 {
            continue;
        }
        let slot = Slot {
            suffix: slot_suffix(width, local, &lines),
            ordinal: slot_ordinal(width, local, &lines),
        };
        slot.validate(width)?;
        *out = Some(slot);
    }
    need(encode_tile(width, &slots) == raw, "tile padding")?;
    Ok(slots)
}
