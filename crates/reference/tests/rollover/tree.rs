//! Persistent radix selector: immutable path-copied node pages and a small root.

use super::codec::{Ordinal, get_str, get_varint, put_str, put_varint};
use super::files::{read_leaf_unit, read_node};
use super::format::{Format, Record};
use super::schema::{RUN_SIZE, Refusal, safe_relative};
use serde::Serialize;
use std::path::Path;

pub const RADIX: usize = 4;
const NODE_MAGIC: &[u8; 4] = b"RLTN";
const NODE_VERSION: u8 = 1;
const ROOT_MAGIC: &[u8; 4] = b"RLRT";
const ROOT_VERSION: u8 = 1;
pub const ROOT_FILE: &str = "tree/root";
pub const STAGED_ROOT_FILE: &str = "tree/root.staged";

macro_rules! tree_work {
    ($($field:ident),+ $(,)?) => {
        #[derive(Clone, Debug, Default, Serialize)]
        pub struct TreeWork {
            $(pub $field: u64,)+
        }
        impl TreeWork {
            pub fn add(&mut self, other: &Self) {
                $(self.$field += other.$field;)+
            }
        }
    };
}
tree_work!(
    root_reads,
    root_bytes_read,
    root_writes,
    root_bytes_written,
    staged_root_writes,
    staged_root_bytes_written,
    node_reads,
    node_bytes_read,
    node_writes,
    node_bytes_written,
    unit_reads,
    unit_bytes_read,
    unit_writes,
    unit_bytes_written,
    path_steps,
    leaf_reads,
    records_checked,
    selections,
    failed_selections,
    retirements,
    request_lookups,
    scanned_segments,
    scanned_records,
    leaf_updates,
    path_copies,
    root_level_increases,
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafEntry {
    pub segment: Ordinal,
    pub format: Format,
    pub path: String,
    pub digest: [u8; 32],
    pub logical_digest: [u8; 32],
    pub bytes: u64,
    pub records: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    Unit(LeafEntry),
    Child {
        path: String,
        digest: [u8; 32],
        bytes: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub domain: String,
    pub level: u8,
    pub prefix: Ordinal,
    pub slots: Vec<Option<Slot>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeAddr {
    pub path: String,
    pub digest: [u8; 32],
    pub bytes: u64,
    pub level: u8,
    pub prefix: Ordinal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootMeta {
    pub revision: u64,
    pub domain: String,
    pub height: u8,
    pub segments: u64,
    pub records: u64,
    pub root_path: String,
    pub root_digest: [u8; 32],
    pub root_bytes: u64,
}

pub fn pow4(exp: u8) -> Result<u128, Refusal> {
    let mut value = 1u128;
    for _ in 0..exp {
        value = value.checked_mul(RADIX as u128).ok_or(Refusal::Overflow)?;
    }
    Ok(value)
}

pub fn digit_at(segment: Ordinal, level: u8) -> Result<usize, Refusal> {
    let digit = (segment.0 / pow4(level - 1)?) % RADIX as u128;
    Ok(digit as usize)
}

pub fn prefix_at(segment: Ordinal, level: u8) -> Result<Ordinal, Refusal> {
    let width = pow4(level)?;
    Ok(Ordinal((segment.0 / width) * width))
}

pub fn height_for_segments(segments: u64) -> Result<u8, Refusal> {
    if segments == 0 {
        return Err(Refusal::BadSelector);
    }
    let mut capacity = RADIX as u128;
    let mut height = 1u8;
    while capacity < segments as u128 {
        capacity = capacity
            .checked_mul(RADIX as u128)
            .ok_or(Refusal::Overflow)?;
        height = height.checked_add(1).ok_or(Refusal::Overflow)?;
    }
    Ok(height)
}

fn encode_leaf(entry: &LeafEntry, out: &mut Vec<u8>) {
    out.push(entry.format as u8);
    put_varint(entry.segment.0, out);
    put_str(&entry.path, out);
    out.extend_from_slice(&entry.digest);
    out.extend_from_slice(&entry.logical_digest);
    put_varint(entry.bytes as u128, out);
    put_varint(entry.records as u128, out);
}

fn decode_leaf(bytes: &[u8], at: &mut usize) -> Result<LeafEntry, Refusal> {
    let format_byte = *bytes.get(*at).ok_or(Refusal::BadMagic)?;
    *at += 1;
    let format = Format::from_byte(format_byte).ok_or(Refusal::BadFormat)?;
    let segment = Ordinal(get_varint(bytes, at)?);
    let path = get_str(bytes, at)?;
    let end = at.checked_add(64).ok_or(Refusal::BadSelector)?;
    if end > bytes.len() {
        return Err(Refusal::BadSelector);
    }
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&bytes[*at..*at + 32]);
    let mut logical_digest = [0u8; 32];
    logical_digest.copy_from_slice(&bytes[*at + 32..end]);
    *at = end;
    let bytes_len = u64::try_from(get_varint(bytes, at)?).map_err(|_| Refusal::Overflow)?;
    let records = u64::try_from(get_varint(bytes, at)?).map_err(|_| Refusal::Overflow)?;
    Ok(LeafEntry {
        segment,
        format,
        path,
        digest,
        logical_digest,
        bytes: bytes_len,
        records,
    })
}

impl Node {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(NODE_MAGIC);
        out.push(NODE_VERSION);
        put_str(&self.domain, &mut out);
        put_varint(self.level as u128, &mut out);
        put_varint(self.prefix.0, &mut out);
        for slot in &self.slots {
            match slot {
                None => out.push(0),
                Some(Slot::Unit(entry)) => {
                    out.push(1);
                    encode_leaf(entry, &mut out);
                }
                Some(Slot::Child {
                    path,
                    digest,
                    bytes,
                }) => {
                    out.push(2);
                    put_str(path, &mut out);
                    out.extend_from_slice(digest);
                    put_varint(*bytes as u128, &mut out);
                }
            }
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() < 5 || &bytes[..4] != NODE_MAGIC {
            return Err(Refusal::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != NODE_VERSION {
            return Err(Refusal::BadVersion);
        }
        at += 1;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(Refusal::BadSelector);
        }
        let level = u8::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        if level == 0 {
            return Err(Refusal::WrongLevel);
        }
        let prefix = Ordinal(get_varint(bytes, &mut at)?);
        let mut slots = Vec::with_capacity(RADIX);
        for _ in 0..RADIX {
            let tag = *bytes.get(at).ok_or(Refusal::BadMagic)?;
            at += 1;
            let slot = match tag {
                0 => None,
                1 => {
                    let entry = decode_leaf(bytes, &mut at)?;
                    Some(Slot::Unit(entry))
                }
                2 => {
                    let path = get_str(bytes, &mut at)?;
                    let end = at.checked_add(32).ok_or(Refusal::BadSelector)?;
                    if end > bytes.len() {
                        return Err(Refusal::BadSelector);
                    }
                    let mut digest = [0u8; 32];
                    digest.copy_from_slice(&bytes[at..end]);
                    at = end;
                    let bytes_len = u64::try_from(get_varint(bytes, &mut at)?)
                        .map_err(|_| Refusal::Overflow)?;
                    Some(Slot::Child {
                        path,
                        digest,
                        bytes: bytes_len,
                    })
                }
                _ => return Err(Refusal::BadSelector),
            };
            slots.push(slot);
        }
        if at != bytes.len() {
            return Err(Refusal::BadSelector);
        }
        Ok(Self {
            domain,
            level,
            prefix,
            slots,
        })
    }

    pub fn validate(
        &self,
        domain: &str,
        expected_level: u8,
        expected_prefix: Ordinal,
    ) -> Result<(), Refusal> {
        if self.domain != domain {
            return Err(Refusal::WrongDomain);
        }
        if self.level != expected_level {
            return Err(Refusal::WrongLevel);
        }
        if self.prefix != expected_prefix {
            return Err(Refusal::WrongPrefix);
        }
        if self.slots.len() != RADIX {
            return Err(Refusal::WrongNode);
        }
        if self.level == 1 {
            for (index, slot) in self.slots.iter().enumerate() {
                if let Some(slot) = slot {
                    let Slot::Unit(entry) = slot else {
                        return Err(Refusal::WrongNode);
                    };
                    let expected = expected_prefix
                        .checked_add(index as u128)
                        .ok_or(Refusal::Overflow)?;
                    if entry.segment != expected {
                        return Err(Refusal::WrongSegment);
                    }
                    if safe_relative(&entry.path).is_none() {
                        return Err(Refusal::InvalidPath);
                    }
                    if entry.bytes == 0 || entry.records == 0 || entry.records > RUN_SIZE as u64 {
                        return Err(Refusal::WrongCount);
                    }
                }
            }
        } else {
            for slot in self.slots.iter().flatten() {
                let Slot::Child { path, bytes, .. } = slot else {
                    return Err(Refusal::WrongNode);
                };
                if safe_relative(path).is_none() {
                    return Err(Refusal::InvalidPath);
                }
                if *bytes == 0 {
                    return Err(Refusal::WrongCount);
                }
            }
        }
        Ok(())
    }
}

impl RootMeta {
    pub fn validate(&self, domain: &str) -> Result<(), Refusal> {
        if self.domain != domain {
            return Err(Refusal::WrongDomain);
        }
        if self.revision == 0 || self.segments == 0 || self.root_bytes == 0 {
            return Err(Refusal::BadSelector);
        }
        if safe_relative(&self.root_path).is_none() {
            return Err(Refusal::InvalidPath);
        }
        let expected_records = self
            .segments
            .checked_mul(RUN_SIZE as u64)
            .ok_or(Refusal::Overflow)?;
        if self.records != expected_records {
            return Err(Refusal::WrongCount);
        }
        if self.height != height_for_segments(self.segments)? {
            return Err(Refusal::WrongLevel);
        }
        Ok(())
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(ROOT_MAGIC);
        out.push(ROOT_VERSION);
        put_str(&self.domain, &mut out);
        put_varint(self.revision as u128, &mut out);
        put_varint(self.height as u128, &mut out);
        put_varint(self.segments as u128, &mut out);
        put_varint(self.records as u128, &mut out);
        put_str(&self.root_path, &mut out);
        out.extend_from_slice(&self.root_digest);
        put_varint(self.root_bytes as u128, &mut out);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() < 5 || &bytes[..4] != ROOT_MAGIC {
            return Err(Refusal::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != ROOT_VERSION {
            return Err(Refusal::BadVersion);
        }
        at += 1;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(Refusal::BadSelector);
        }
        let revision = u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        let height = u8::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        let segments = u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        let records = u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        let root_path = get_str(bytes, &mut at)?;
        let end = at.checked_add(32).ok_or(Refusal::BadSelector)?;
        if end > bytes.len() {
            return Err(Refusal::BadSelector);
        }
        let mut root_digest = [0u8; 32];
        root_digest.copy_from_slice(&bytes[at..end]);
        at = end;
        let root_bytes =
            u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        if at != bytes.len() {
            return Err(Refusal::BadSelector);
        }
        Ok(Self {
            revision,
            domain,
            height,
            segments,
            records,
            root_path,
            root_digest,
            root_bytes,
        })
    }
}

pub fn locate_entry(
    root: &Path,
    domain: &str,
    meta: &RootMeta,
    segment: Ordinal,
    work: &mut TreeWork,
) -> Result<LeafEntry, Refusal> {
    if segment.0 >= meta.segments as u128 {
        return Err(Refusal::BeyondHead);
    }
    let mut addr = NodeAddr {
        path: meta.root_path.clone(),
        digest: meta.root_digest,
        bytes: meta.root_bytes,
        level: meta.height,
        prefix: Ordinal::ZERO,
    };
    loop {
        let node = read_node(root, domain, &addr, work)?;
        work.path_steps += 1;
        let digit = digit_at(segment, addr.level)?;
        let slot = node.slots[digit].as_ref().ok_or(Refusal::Gap)?;
        if addr.level == 1 {
            let Slot::Unit(entry) = slot else {
                return Err(Refusal::WrongNode);
            };
            if entry.segment != segment {
                return Err(Refusal::WrongSegment);
            }
            return Ok(entry.clone());
        }
        let Slot::Child {
            path: child_path,
            digest: child_digest,
            bytes: child_bytes,
        } = slot
        else {
            return Err(Refusal::WrongNode);
        };
        let prefix = Ordinal(addr.prefix.0 + digit as u128 * pow4(addr.level - 1)?);
        addr = NodeAddr {
            path: child_path.clone(),
            digest: *child_digest,
            bytes: *child_bytes,
            level: addr.level - 1,
            prefix,
        };
    }
}

pub fn read_segment(
    root: &Path,
    domain: &str,
    meta: &RootMeta,
    segment: Ordinal,
    work: &mut TreeWork,
) -> Result<(LeafEntry, Vec<Record>), Refusal> {
    let entry = locate_entry(root, domain, meta, segment, work)?;
    let records = read_leaf_unit(root, domain, &entry, work)?;
    Ok((entry, records))
}
