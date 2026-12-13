//! On-disk packets, 64-byte identity/integrity guards and 16-byte page
//! locators. Every read goes back through these files.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use lz4_flex::block::decompress_into;
use sha2::{Digest, Sha256};

use crate::scheme::{Layout, Mode, Placement};
use crate::shapes::{COHORTS, PAGE_BYTES, PAGES, Shape};

pub const PACKET_BYTES: usize = 4096;
pub const GUARD_BYTES: usize = 64;
pub const LOCATOR_BYTES: usize = 16;
pub const GUARDED_BYTES: usize = PACKET_BYTES + GUARD_BYTES;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub struct Locator {
    pub packet: u32,
    pub offset: u16,
    pub length: u16,
    pub plain_len: u16,
    pub codec: u8,
    pub cohort: u8,
    pub span: u8,
    pub flags: u8,
    pub tag: u16,
}

impl Locator {
    pub fn to_bytes(&self) -> [u8; LOCATOR_BYTES] {
        let mut raw = [0u8; LOCATOR_BYTES];
        raw[0..4].copy_from_slice(&self.packet.to_be_bytes());
        raw[4..6].copy_from_slice(&self.offset.to_be_bytes());
        raw[6..8].copy_from_slice(&self.length.to_be_bytes());
        raw[8..10].copy_from_slice(&self.plain_len.to_be_bytes());
        raw[10] = self.codec;
        raw[11] = self.cohort;
        raw[12] = self.span;
        raw[13] = self.flags;
        raw[14..16].copy_from_slice(&self.tag.to_be_bytes());
        raw
    }

    pub fn from_bytes(raw: &[u8; LOCATOR_BYTES]) -> Locator {
        Locator {
            packet: u32::from_be_bytes(raw[0..4].try_into().expect("locator packet")),
            offset: u16::from_be_bytes(raw[4..6].try_into().expect("locator offset")),
            length: u16::from_be_bytes(raw[6..8].try_into().expect("locator length")),
            plain_len: u16::from_be_bytes(raw[8..10].try_into().expect("locator plain")),
            codec: raw[10],
            cohort: raw[11],
            span: raw[12],
            flags: raw[13],
            tag: u16::from_be_bytes(raw[14..16].try_into().expect("locator tag")),
        }
    }
}

fn page_tag(shape: Shape, page: usize, cohort: u8, plain_len: usize) -> u16 {
    let mut hasher = Sha256::new();
    hasher.update(shape.name().as_bytes());
    hasher.update([0u8]);
    hasher.update((page as u32).to_be_bytes());
    hasher.update([cohort]);
    hasher.update((plain_len as u16).to_be_bytes());
    let digest = hasher.finalize();
    u16::from_be_bytes([digest[0], digest[1]])
}

pub(crate) fn guard_bytes(
    shape: Shape,
    mode: Mode,
    packet: usize,
    cohort: u8,
    payload: &[u8; PACKET_BYTES],
) -> [u8; GUARD_BYTES] {
    let mut hasher = Sha256::new();
    hasher.update(shape.name().as_bytes());
    hasher.update([0u8]);
    hasher.update([mode.code()]);
    hasher.update((packet as u64).to_be_bytes());
    hasher.update([cohort]);
    hasher.update(payload);
    let digest = hasher.finalize();

    let mut guard = [0u8; GUARD_BYTES];
    guard[0..8].copy_from_slice(&(packet as u64).to_be_bytes());
    guard[8] = cohort;
    guard[9] = mode.code();
    guard[12..44].copy_from_slice(&digest);
    guard
}

pub(crate) fn check_guard(
    guard: &[u8; GUARD_BYTES],
    shape: Shape,
    mode: Mode,
    packet: usize,
    cohort: u8,
    payload: &[u8; PACKET_BYTES],
) -> Result<(), String> {
    if guard[10..12] != [0, 0] || guard[44..GUARD_BYTES] != [0u8; 20] {
        return Err(format!("packet {packet}: non-zero guard padding"));
    }
    let recorded_packet = u64::from_be_bytes(guard[0..8].try_into().expect("guard packet"));
    if recorded_packet != packet as u64 {
        return Err(format!(
            "packet {packet}: guard identifies packet {recorded_packet}"
        ));
    }
    if guard[8] != cohort || guard[9] != mode.code() {
        return Err(format!("packet {packet}: guard identity mismatch"));
    }
    let expected = guard_bytes(shape, mode, packet, cohort, payload);
    if guard[12..44] != expected[12..44] {
        return Err(format!("packet {packet}: guard digest mismatch"));
    }
    Ok(())
}

pub struct Written {
    pub pages_path: PathBuf,
    pub locators_path: PathBuf,
    pub pages_sha256: String,
    pub locators_sha256: String,
}

pub fn write(root: &Path, shape: Shape, mode: Mode, layout: &Layout) -> Result<Written, String> {
    let dir = root.join(shape.slug()).join(mode.slug());
    fs::create_dir_all(&dir).map_err(|err| format!("create {}: {err}", dir.display()))?;

    let packets = layout.packets.len();
    let mut payloads = vec![0u8; packets * PACKET_BYTES];
    for block in &layout.blocks {
        let mut cursor = block.offset as usize;
        let mut remaining = block.bytes.as_slice();
        for index in 0..block.span as usize {
            let base = (block.packet as usize + index) * PACKET_BYTES;
            let take = remaining.len().min(PACKET_BYTES - cursor);
            payloads[base + cursor..base + cursor + take].copy_from_slice(&remaining[..take]);
            remaining = &remaining[take..];
            cursor = 0;
        }
        if !remaining.is_empty() {
            return Err(format!("{}: block exceeds its packets", mode.name()));
        }
    }

    let mut bytes = Vec::with_capacity(packets * GUARDED_BYTES);
    for index in 0..packets {
        let payload: &[u8; PACKET_BYTES] = payloads
            [index * PACKET_BYTES..(index + 1) * PACKET_BYTES]
            .try_into()
            .expect("packet slice");
        bytes.extend_from_slice(payload);
        bytes.extend_from_slice(&guard_bytes(
            shape,
            mode,
            index,
            layout.packets[index].cohort,
            payload,
        ));
    }

    let pages_path = dir.join("pages.bin");
    let mut pages_file = File::create(&pages_path).map_err(|err| format!("create pages: {err}"))?;
    pages_file
        .write_all(&bytes)
        .map_err(|err| format!("write pages: {err}"))?;
    pages_file
        .sync_all()
        .map_err(|err| format!("sync pages: {err}"))?;

    let placements = layout.placements();
    let mut locator_bytes = vec![0u8; PAGES * LOCATOR_BYTES];
    for (page, placement) in placements.iter().enumerate() {
        let raw = locator_for(shape, page, placement).to_bytes();
        locator_bytes[page * LOCATOR_BYTES..(page + 1) * LOCATOR_BYTES].copy_from_slice(&raw);
    }
    let locators_path = dir.join("locators.bin");
    let mut locator_file =
        File::create(&locators_path).map_err(|err| format!("create locators: {err}"))?;
    locator_file
        .write_all(&locator_bytes)
        .map_err(|err| format!("write locators: {err}"))?;
    locator_file
        .sync_all()
        .map_err(|err| format!("sync locators: {err}"))?;

    Ok(Written {
        pages_path,
        locators_path,
        pages_sha256: sha256_hex(&bytes),
        locators_sha256: sha256_hex(&locator_bytes),
    })
}

fn locator_for(shape: Shape, page: usize, placement: &Placement) -> Locator {
    let cohort = (page % COHORTS) as u8;
    Locator {
        packet: placement.packet,
        offset: placement.offset,
        length: placement.length,
        plain_len: placement.plain_len,
        codec: placement.codec,
        cohort,
        span: placement.span,
        flags: 0,
        tag: page_tag(shape, page, cohort, placement.plain_len as usize),
    }
}

pub struct PageRead {
    pub block: Vec<u8>,
    pub slot: usize,
    pub packets: u64,
}

pub struct Store {
    dir: PathBuf,
    shape: Shape,
    mode: Mode,
    locators: Vec<u8>,
}

impl Store {
    pub fn open(root: &Path, shape: Shape, mode: Mode, expected: &str) -> Result<Store, String> {
        let dir = root.join(shape.slug()).join(mode.slug());
        let mut locators = vec![0u8; PAGES * LOCATOR_BYTES];
        let mut f = File::open(dir.join("locators.bin")).map_err(|e| e.to_string())?;
        f.read_exact(&mut locators).map_err(|e| e.to_string())?;
        if f.metadata().map_err(|e| e.to_string())?.len() != locators.len() as u64
            || sha256_hex(&locators) != expected
        {
            return Err("locator generation mismatch".into());
        }
        Ok(Store {
            dir,
            shape,
            mode,
            locators,
        })
    }

    pub fn pages_path(&self) -> PathBuf {
        self.dir.join("pages.bin")
    }

    fn expected_plain(&self) -> usize {
        if self.mode.page_level() {
            PAGE_BYTES
        } else {
            crate::scheme::GROUP_BYTES
        }
    }

    /// One indexed point: locator lookup, cohort authorization, guard
    /// verification, bounded decode, then exact block bytes.
    pub fn read(&self, page: usize, auth_cohort: u8) -> Result<PageRead, String> {
        if page >= PAGES {
            return Err("page outside pinned directory".into());
        }
        let cohort = (page % COHORTS) as u8;
        if auth_cohort != cohort {
            return Err(format!("page {page}: cohort authorization mismatch"));
        }

        let raw = self.locators[page * LOCATOR_BYTES..(page + 1) * LOCATOR_BYTES]
            .try_into()
            .expect("fixed locator width");
        let locator = Locator::from_bytes(raw);

        if locator.flags != 0 {
            return Err(format!("page {page}: locator flags set"));
        }
        if locator.cohort != cohort {
            return Err(format!("page {page}: locator cohort mismatch"));
        }
        if locator.plain_len as usize != self.expected_plain() {
            return Err(format!("page {page}: locator plain length mismatch"));
        }
        if locator.tag != page_tag(self.shape, page, cohort, locator.plain_len as usize) {
            return Err(format!("page {page}: locator identity tag mismatch"));
        }
        if locator.span == 0
            || locator.span as usize > self.expected_plain() / PAGE_BYTES
            || locator.codec > 1
        {
            return Err(format!("page {page}: locator encoding is invalid"));
        }

        let span = locator.span as usize;
        let mut pages_file =
            File::open(self.pages_path()).map_err(|err| format!("open pages: {err}"))?;
        let mut payloads = Vec::with_capacity(span * PACKET_BYTES);
        for index in 0..span {
            let packet = locator.packet as usize + index;
            let mut raw = vec![0u8; GUARDED_BYTES];
            pages_file
                .seek(SeekFrom::Start((packet as u64) * GUARDED_BYTES as u64))
                .map_err(|err| format!("seek packet {packet}: {err}"))?;
            pages_file
                .read_exact(&mut raw)
                .map_err(|err| format!("read packet {packet}: {err}"))?;
            let (payload, guard) = raw.split_at(PACKET_BYTES);
            let payload: &[u8; PACKET_BYTES] = payload.try_into().expect("payload slice");
            let guard: &[u8; GUARD_BYTES] = guard.try_into().expect("guard slice");
            check_guard(
                guard,
                self.shape,
                self.mode,
                packet,
                locator.cohort,
                payload,
            )?;
            payloads.extend_from_slice(payload);
        }

        let start = locator.offset as usize;
        let end = start + locator.length as usize;
        if end > payloads.len() {
            return Err(format!("page {page}: locator range exceeds packets"));
        }
        let stored = &payloads[start..end];
        let plain_len = locator.plain_len as usize;
        let block = if locator.codec == 0 {
            if stored.len() != plain_len {
                return Err(format!("page {page}: raw length mismatch"));
            }
            stored.to_vec()
        } else {
            let mut out = vec![0u8; plain_len];
            let written = decompress_into(stored, &mut out)
                .map_err(|err| format!("page {page}: decompress failed: {err}"))?;
            if written != plain_len {
                return Err(format!("page {page}: decoded length mismatch"));
            }
            out
        };

        let slot = if self.mode.page_level() {
            0
        } else {
            (page / 4) % 4
        };
        Ok(PageRead {
            block,
            slot,
            packets: span as u64,
        })
    }
}
