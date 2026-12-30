//! Fixed shoal widths: scoped 16 B names, unordered 21-slot pages, 104 B capsules.
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub type Id = [u8; 16];
pub type Result<T> = std::result::Result<T, &'static str>;

pub const ENTRY: usize = 24;
pub const PAGE: usize = 512;
pub const SLOTS: usize = 21;
pub const CAPSULE: usize = 104;
pub const SECTOR: usize = 512;
pub const FRONT: usize = 8;
pub const SHARDS: usize = 4;
pub const HOT: usize = 0;

pub fn map_name(id: &str, side: bool) -> Result<Id> {
    if id.len() != 7 || !id.is_ascii() {
        return Err("outside seven-byte fixture");
    }
    let mut name = [0u8; 16];
    name[0] = 1 + u8::from(side);
    name[9..16].copy_from_slice(id.as_bytes());
    Ok(name)
}

pub fn shard(name: &Id) -> usize {
    let hash = Sha256::digest(name);
    usize::from(u16::from_be_bytes([hash[0], hash[1]])) % SHARDS
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn intent_bytes(hex: &str) -> Result<[u8; 32]> {
    if hex.len() != 64 {
        return Err("intent width");
    }
    let mut out = [0u8; 32];
    for (i, pair) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let high = hex_value(pair[0]).ok_or("intent hex")?;
        let low = hex_value(pair[1]).ok_or("intent hex")?;
        out[i] = (high << 4) | low;
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Capsule {
    pub scope: u8,
    pub name: Id,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub position: u64,
    pub events: u16,
    pub conflict: [u8; 5],
}

impl Capsule {
    pub fn encode(self) -> [u8; CAPSULE] {
        let mut out = [0u8; CAPSULE];
        out[0] = self.scope;
        out[1..17].copy_from_slice(&self.name);
        out[17..49].copy_from_slice(&self.intent);
        out[49..89].copy_from_slice(&self.origin);
        out[89..97].copy_from_slice(&self.position.to_le_bytes());
        out[97..99].copy_from_slice(&self.events.to_le_bytes());
        out[99..104].copy_from_slice(&self.conflict);
        out
    }

    pub fn decode(raw: &[u8; CAPSULE]) -> Result<Self> {
        if !matches!(raw[0], 1 | 2)
            || raw[1] != raw[0]
            || !raw[2..10].iter().all(|&byte| byte == 0)
            || !raw[10..17]
                .iter()
                .all(|&byte| byte.is_ascii_graphic() || byte == b'/')
        {
            return Err("bad capsule name");
        }
        let position = u64::from_le_bytes(raw[89..97].try_into().unwrap());
        if position == 0 {
            return Err("zero position");
        }
        Ok(Self {
            scope: raw[0],
            name: raw[1..17].try_into().unwrap(),
            intent: raw[17..49].try_into().unwrap(),
            origin: raw[49..89].try_into().unwrap(),
            position,
            events: u16::from_le_bytes(raw[97..99].try_into().unwrap()),
            conflict: raw[99..104].try_into().unwrap(),
        })
    }

    pub fn intent_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for byte in self.intent {
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 15)] as char);
        }
        out
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub shard: u8,
    pub entries: Vec<(Id, u64)>,
}

impl Page {
    pub fn new(shard: usize, entries: Vec<(Id, u64)>) -> Result<Self> {
        if shard >= SHARDS || entries.is_empty() || entries.len() > SLOTS {
            return Err("page shape");
        }
        let mut names = BTreeSet::new();
        if entries
            .iter()
            .any(|entry| entry.1 == 0 || self::shard(&entry.0) != shard || !names.insert(entry.0))
        {
            return Err("page names");
        }
        Ok(Self {
            shard: shard as u8,
            entries,
        })
    }

    pub fn find(&self, name: &Id) -> Option<u64> {
        self.entries
            .iter()
            .find_map(|(entry, ordinal)| (entry == name).then_some(*ordinal))
    }

    pub fn encode(&self) -> Result<[u8; PAGE]> {
        let _ = Self::new(usize::from(self.shard), self.entries.clone())?;
        let mut out = [0u8; PAGE];
        out[0] = self.shard;
        out[1] = self.entries.len() as u8;
        for (at, (name, ordinal)) in self.entries.iter().enumerate() {
            let start = 8 + at * ENTRY;
            out[start..start + 16].copy_from_slice(name);
            out[start + 16..start + 24].copy_from_slice(&ordinal.to_le_bytes());
        }
        Ok(out)
    }

    pub fn decode(raw: &[u8; PAGE]) -> Result<Self> {
        let shard = usize::from(raw[0]);
        let count = usize::from(raw[1]);
        if shard >= SHARDS
            || !(1..=SLOTS).contains(&count)
            || raw[2..8].iter().any(|&byte| byte != 0)
        {
            return Err("bad page header");
        }
        let used = 8 + count * ENTRY;
        if raw[used..].iter().any(|&byte| byte != 0) {
            return Err("noncanonical page padding");
        }
        let mut entries = Vec::with_capacity(count);
        for chunk in raw[8..used].as_chunks::<ENTRY>().0 {
            entries.push((
                chunk[..16].try_into().unwrap(),
                u64::from_le_bytes(chunk[16..24].try_into().unwrap()),
            ));
        }
        Self::new(shard, entries)
    }
}
