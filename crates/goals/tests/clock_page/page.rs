//! Bounded 512 B navigation and selector pages with exact clock entries.

use std::collections::BTreeMap;

pub const PAGE_BYTES: usize = 512;
pub const PAGE_HEADER: usize = 32;
pub const NAV_ENTRY: usize = 16;
pub const NAV_CAPACITY: usize = (PAGE_BYTES - PAGE_HEADER) / NAV_ENTRY;
pub const SELECTOR_ENTRY: usize = 80;
pub const SELECTOR_CAPACITY: usize = (PAGE_BYTES - PAGE_HEADER) / SELECTOR_ENTRY;
pub const BODY_SECTORS: u64 = 2;
pub const DENSE_NAV_ENTRY: usize = 8;
pub const DENSE_NAV_CAPACITY: usize = (PAGE_BYTES - PAGE_HEADER) / DENSE_NAV_ENTRY;
pub const MAX_NAV_PAGES: u32 = 16;

const FORMAT: u8 = 1;
const NAV_MAGIC: &[u8; 4] = b"QCPN";
const SEL_MAGIC: &[u8; 4] = b"QCPS";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PageKind {
    Nav,
    Selector,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageKey {
    pub kind: PageKind,
    pub generation: u64,
    pub key: u32,
    pub index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavEntry {
    pub recorded: u64,
    pub effective: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectorEntry {
    pub recorded: u64,
    pub effective: i64,
    pub version_id: u32,
    pub body_sector: u32,
    pub deleted: bool,
    pub operation: u8,
    pub predecessor: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageError {
    Missing,
    Corrupted,
    Stale,
    Denied,
    Incomplete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decoded {
    Nav(Vec<NavEntry>),
    Selector(Vec<SelectorEntry>),
}

fn fnv(data: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &byte in data {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn put_u16(out: &mut [u8], at: usize, value: u16) {
    out[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut [u8], at: usize, value: u64) {
    out[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn get_u16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn get_u32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn get_u64(data: &[u8], at: usize) -> u64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[at..at + 8]);
    u64::from_le_bytes(bytes)
}

fn encode_header(
    kind: PageKind,
    generation: u64,
    key: u32,
    index: u32,
    total: u32,
    count: u16,
) -> [u8; PAGE_HEADER] {
    let mut header = [0u8; PAGE_HEADER];
    header[0..4].copy_from_slice(match kind {
        PageKind::Nav => NAV_MAGIC,
        PageKind::Selector => SEL_MAGIC,
    });
    header[4] = FORMAT;
    header[5] = match kind {
        PageKind::Nav => 0,
        PageKind::Selector => 1,
    };
    put_u16(&mut header, 6, count);
    put_u64(&mut header, 8, generation);
    put_u32(&mut header, 16, key);
    put_u32(&mut header, 20, index);
    put_u32(&mut header, 24, total);
    header
}

fn encode_nav(key: PageKey, total: u32, entries: &[NavEntry]) -> Vec<u8> {
    assert!(entries.len() <= NAV_CAPACITY);
    let mut out = vec![0u8; PAGE_BYTES];
    out[..PAGE_HEADER].copy_from_slice(&encode_header(
        PageKind::Nav,
        key.generation,
        key.key,
        key.index,
        total,
        entries.len() as u16,
    ));
    for (i, entry) in entries.iter().enumerate() {
        let at = PAGE_HEADER + i * NAV_ENTRY;
        put_u64(&mut out, at, entry.recorded);
        put_u64(&mut out, at + 8, entry.effective as u64);
    }
    let checksum = fnv(&out);
    put_u32(&mut out, 28, checksum);
    out
}

fn encode_selector(key: PageKey, total: u32, entries: &[SelectorEntry]) -> Vec<u8> {
    assert!(entries.len() <= SELECTOR_CAPACITY);
    let mut out = vec![0u8; PAGE_BYTES];
    out[..PAGE_HEADER].copy_from_slice(&encode_header(
        PageKind::Selector,
        key.generation,
        key.key,
        key.index,
        total,
        entries.len() as u16,
    ));
    for (i, entry) in entries.iter().enumerate() {
        let at = PAGE_HEADER + i * SELECTOR_ENTRY;
        put_u64(&mut out, at, entry.recorded);
        put_u64(&mut out, at + 8, entry.effective as u64);
        put_u32(&mut out, at + 16, entry.version_id);
        put_u32(&mut out, at + 20, entry.body_sector);
        out[at + 24] = u8::from(entry.deleted);
        out[at + 25] = entry.operation;
        put_u32(&mut out, at + 26, entry.predecessor.unwrap_or(u32::MAX));
    }
    let checksum = fnv(&out);
    put_u32(&mut out, 28, checksum);
    out
}

struct Photo {
    total: u32,
    count: usize,
}

fn check_header(data: &[u8], expected: PageKey) -> Result<Photo, PageError> {
    if data.len() != PAGE_BYTES {
        return Err(PageError::Corrupted);
    }
    let magic = match expected.kind {
        PageKind::Nav => NAV_MAGIC,
        PageKind::Selector => SEL_MAGIC,
    };
    if &data[0..4] != magic || data[4] != FORMAT {
        return Err(PageError::Corrupted);
    }
    if data[5] != u8::from(expected.kind == PageKind::Selector) {
        return Err(PageError::Corrupted);
    }
    let stored = get_u32(data, 28);
    let mut rest = data.to_vec();
    rest[28..32].fill(0);
    if fnv(&rest) != stored {
        return Err(PageError::Corrupted);
    }
    let header_generation = get_u64(data, 8);
    let key = get_u32(data, 16);
    let index = get_u32(data, 20);
    if header_generation != expected.generation || key != expected.key || index != expected.index {
        return Err(PageError::Stale);
    }
    let total = get_u32(data, 24);
    let count = usize::from(get_u16(data, 6));
    let capacity = match expected.kind {
        PageKind::Nav => NAV_CAPACITY,
        PageKind::Selector => SELECTOR_CAPACITY,
    };
    if count > capacity || total == 0 || index >= total {
        return Err(PageError::Corrupted);
    }
    Ok(Photo { total, count })
}

#[derive(Clone, Debug)]
pub struct PageStore {
    pages: BTreeMap<PageKey, Vec<u8>>,
    pub base_sector: u64,
}

impl PageStore {
    pub fn new() -> Self {
        Self {
            pages: BTreeMap::new(),
            base_sector: 0,
        }
    }

    pub fn write_nav(&mut self, key: PageKey, total: u32, entries: &[NavEntry]) {
        assert_eq!(key.kind, PageKind::Nav);
        self.pages.insert(key, encode_nav(key, total, entries));
    }

    pub fn write_selector(&mut self, key: PageKey, total: u32, entries: &[SelectorEntry]) {
        assert_eq!(key.kind, PageKind::Selector);
        self.pages.insert(key, encode_selector(key, total, entries));
    }

    pub fn forget(&mut self, key: PageKey) {
        self.pages.remove(&key);
    }

    pub fn corrupt(&mut self, key: PageKey, entry_byte: usize) {
        let page = self.pages.get_mut(&key).expect("page exists");
        let at = (PAGE_HEADER + entry_byte) % PAGE_BYTES;
        page[at] ^= 0x5a;
    }

    pub fn make_stale(&mut self, key: PageKey, stale_generation: u64) {
        let page = self.pages.get_mut(&key).expect("page exists");
        // Rewrite a valid header generation without the body changing.
        let kind = key.kind;
        let magic = match kind {
            PageKind::Nav => NAV_MAGIC,
            PageKind::Selector => SEL_MAGIC,
        };
        page[28..32].fill(0);
        page[0..4].copy_from_slice(magic);
        put_u64(page, 8, stale_generation);
        let checksum = fnv(page);
        put_u32(page, 28, checksum);
    }

    pub fn relocate(&self, delta: u64) -> Self {
        let mut moved = self.clone();
        moved.base_sector = self.base_sector + delta;
        moved
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(self.pages.len() as u32).to_le_bytes());
        for (key, page) in &self.pages {
            out.push(u8::from(key.kind == PageKind::Selector));
            out.extend_from_slice(&key.generation.to_le_bytes());
            out.extend_from_slice(&key.key.to_le_bytes());
            out.extend_from_slice(&key.index.to_le_bytes());
            out.extend_from_slice(page);
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 4 {
            return None;
        }
        let count = get_u32(bytes, 0) as usize;
        let mut at = 4usize;
        let mut pages = BTreeMap::new();
        for _ in 0..count {
            let record = 1 + 8 + 4 + 4 + PAGE_BYTES;
            if at + record > bytes.len() {
                return None;
            }
            let kind = if bytes[at] == 0 {
                PageKind::Nav
            } else {
                PageKind::Selector
            };
            let generation = get_u64(bytes, at + 1);
            let key = get_u32(bytes, at + 9);
            let index = get_u32(bytes, at + 13);
            let page = bytes[at + 17..at + 17 + PAGE_BYTES].to_vec();
            pages.insert(
                PageKey {
                    kind,
                    generation,
                    key,
                    index,
                },
                page,
            );
            at += record;
        }
        if at != bytes.len() {
            return None;
        }
        Some(Self {
            pages,
            base_sector: 0,
        })
    }

    pub fn read(&self, key: PageKey, access: Access) -> Result<Decoded, PageError> {
        if access == Access::Denied {
            return Err(PageError::Denied);
        }
        let data = self.pages.get(&key).ok_or(PageError::Missing)?;
        let photo = check_header(data, key)?;
        match key.kind {
            PageKind::Nav => {
                let mut entries = Vec::with_capacity(photo.count);
                for i in 0..photo.count {
                    let at = PAGE_HEADER + i * NAV_ENTRY;
                    let recorded = get_u64(data, at);
                    let effective = get_u64(data, at + 8) as i64;
                    if let Some(previous) = entries.last() {
                        let previous: &NavEntry = previous;
                        if recorded <= previous.recorded {
                            return Err(PageError::Corrupted);
                        }
                    }
                    entries.push(NavEntry {
                        recorded,
                        effective,
                    });
                }
                Ok(Decoded::Nav(entries))
            }
            PageKind::Selector => {
                let mut entries = Vec::with_capacity(photo.count);
                for i in 0..photo.count {
                    let at = PAGE_HEADER + i * SELECTOR_ENTRY;
                    let recorded = get_u64(data, at);
                    let effective = get_u64(data, at + 8) as i64;
                    let version_id = get_u32(data, at + 16);
                    let body_sector = get_u32(data, at + 20);
                    let deleted = match data[at + 24] {
                        0 => false,
                        1 => true,
                        _ => return Err(PageError::Corrupted),
                    };
                    let operation = data[at + 25];
                    if operation > 3 {
                        return Err(PageError::Corrupted);
                    }
                    let raw_predecessor = get_u32(data, at + 26);
                    let predecessor = (raw_predecessor != u32::MAX).then_some(raw_predecessor);
                    entries.push(SelectorEntry {
                        recorded,
                        effective,
                        version_id,
                        body_sector,
                        deleted,
                        operation,
                        predecessor,
                    });
                }
                Ok(Decoded::Selector(entries))
            }
        }
    }

    pub fn nav_total(&self, key: PageKey) -> Option<u32> {
        let data = self.pages.get(&key)?;
        check_header(data, key).ok().map(|photo| photo.total)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Present,
    Denied,
}
