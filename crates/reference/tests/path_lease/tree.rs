//! Persistent radix directory types: immutable node pages, leaf units and root.

use super::codec::{Ordinal, get_str, get_varint, put_str, put_varint};
use super::format::Format;
use super::schema::{RUN_SIZE, Refusal, safe_relative};
use serde::{Deserialize, Serialize};

pub const RADIX: usize = 4;
const NODE_MAGIC: &[u8; 4] = b"PLND";
const NODE_VERSION: u8 = 1;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageKind {
    Node,
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRef {
    pub path: String,
    pub digest: [u8; 32],
    pub bytes: u64,
    pub kind: PageKind,
}

impl PageRef {
    pub fn node(addr: &NodeAddr) -> Self {
        Self {
            path: addr.path.clone(),
            digest: addr.digest,
            bytes: addr.bytes,
            kind: PageKind::Node,
        }
    }

    pub fn unit(entry: &LeafEntry) -> Self {
        Self {
            path: entry.path.clone(),
            digest: entry.digest,
            bytes: entry.bytes,
            kind: PageKind::Unit,
        }
    }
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

    pub fn head(&self) -> Ordinal {
        Ordinal(self.records as u128)
    }
}
