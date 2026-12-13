//! Bounded read-back and fail-closed mutation controls.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::Serialize;

use crate::physical::{GUARDED_BYTES, LOCATOR_BYTES, Locator, PACKET_BYTES, Store, Written};
use crate::scheme::{Layout, Mode};
use crate::shapes::{COHORTS, PAGE_BYTES, PAGES, Shape, Source};

const GROUP_PLAIN: usize = PAGE_BYTES * 4;
const CONTROL_PAGE: usize = 1;
const CONTROL_PEER: usize = CONTROL_PAGE + 4;

#[derive(Serialize)]
pub struct Control {
    pub shape: &'static str,
    pub mode: &'static str,
    pub control: &'static str,
    pub rejected: bool,
}

pub struct Outcome {
    pub pages: u64,
    pub blocks: u64,
    pub packets: u64,
    pub max_span: u64,
    pub restorations: u64,
    pub cohort_checks: u64,
    pub controls: Vec<Control>,
}

fn block_matches(block: &[u8], source: &Source, mode: Mode, page: usize) -> bool {
    if mode.page_level() {
        return block == source.page(page);
    }
    if block.len() != GROUP_PLAIN {
        return false;
    }
    let start = (page / 16) * 16 + page % COHORTS;
    for (index, offset) in [0usize, 4, 8, 12].into_iter().enumerate() {
        let expected = source.page(start + offset);
        if block[index * PAGE_BYTES..(index + 1) * PAGE_BYTES] != *expected {
            return false;
        }
    }
    true
}

fn read_region(path: &Path, offset: usize, out: &mut [u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|err| format!("open {}: {err}", path.display()))?;
    file.seek(SeekFrom::Start(offset as u64))
        .map_err(|err| format!("seek {offset}: {err}"))?;
    file.read_exact(out)
        .map_err(|err| format!("read {offset}: {err}"))
}

fn write_region(path: &Path, offset: u64, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|err| format!("open {}: {err}", path.display()))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|err| format!("seek {offset}: {err}"))?;
    file.write_all(bytes)
        .map_err(|err| format!("write {offset}: {err}"))?;
    file.sync_all()
        .map_err(|err| format!("sync {offset}: {err}"))
}

fn patch_probe(
    path: &Path,
    offset: usize,
    mutated: &[u8],
    probe: &dyn Fn() -> Result<(), String>,
) -> Result<bool, String> {
    let mut saved = vec![0u8; mutated.len()];
    read_region(path, offset, &mut saved)?;
    write_region(path, offset as u64, mutated)?;
    let rejected = probe().is_err();
    write_region(path, offset as u64, &saved)?;
    Ok(rejected)
}

fn truncate_probe(
    path: &Path,
    len: u64,
    probe: &dyn Fn() -> Result<(), String>,
) -> Result<bool, String> {
    let original = fs::read(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|err| format!("open {}: {err}", path.display()))?;
    file.set_len(len)
        .map_err(|err| format!("truncate {len}: {err}"))?;
    drop(file);
    let rejected = probe().is_err();
    fs::write(path, &original).map_err(|err| format!("restore {}: {err}", path.display()))?;
    Ok(rejected)
}

fn record(
    out: &mut Vec<Control>,
    shape: Shape,
    mode: Mode,
    control: &'static str,
    rejected: bool,
) -> Result<(), String> {
    if !rejected {
        return Err(format!(
            "{} {}: control {control} was not rejected",
            shape.name(),
            mode.name()
        ));
    }
    out.push(Control {
        shape: shape.name(),
        mode: mode.name(),
        control,
        rejected: true,
    });
    Ok(())
}

fn controls(
    store: &Store,
    written: &Written,
    source: &Source,
    mode: Mode,
) -> Result<(Vec<Control>, u64), String> {
    let shape = source.shape();
    let page = CONTROL_PAGE;
    let cohort = (page % COHORTS) as u8;
    let root = written
        .pages_path
        .ancestors()
        .nth(3)
        .ok_or("bad row path")?;
    let probe = || {
        Store::open(root, shape, mode, &written.locators_sha256)?
            .read(page, cohort)
            .map(|_| ())
    };
    let mut out = Vec::new();
    let mut restorations = 0u64;

    record(
        &mut out,
        shape,
        mode,
        "wrong_cohort_authorization",
        store.read(page, (cohort + 1) % COHORTS as u8).is_err(),
    )?;

    let mut raw = [0u8; LOCATOR_BYTES];
    read_region(&written.locators_path, page * LOCATOR_BYTES, &mut raw)?;
    let locator = Locator::from_bytes(&raw);
    let locator_offset = page * LOCATOR_BYTES;
    let payload_offset = locator.packet as usize * GUARDED_BYTES;
    let guard_offset = payload_offset + PACKET_BYTES;

    let mut byte = [0u8; 1];
    read_region(
        &written.pages_path,
        payload_offset + locator.offset as usize,
        &mut byte,
    )?;
    byte[0] ^= 0x80;
    let rejected = patch_probe(
        &written.pages_path,
        payload_offset + locator.offset as usize,
        &byte,
        &probe,
    )?;
    record(&mut out, shape, mode, "packet_payload_tamper", rejected)?;
    restorations += 1;

    let mut digest = [0u8; 1];
    read_region(&written.pages_path, guard_offset + 12, &mut digest)?;
    digest[0] ^= 0x80;
    let rejected = patch_probe(&written.pages_path, guard_offset + 12, &digest, &probe)?;
    record(
        &mut out,
        shape,
        mode,
        "packet_guard_digest_tamper",
        rejected,
    )?;
    restorations += 1;

    let mut identity = [0u8; 1];
    read_region(&written.pages_path, guard_offset + 8, &mut identity)?;
    identity[0] = cohort.wrapping_add(1) % COHORTS as u8;
    let rejected = patch_probe(&written.pages_path, guard_offset + 8, &identity, &probe)?;
    record(
        &mut out,
        shape,
        mode,
        "packet_guard_identity_tamper",
        rejected,
    )?;
    restorations += 1;

    let mut cohort_byte = [0u8; 1];
    read_region(
        &written.locators_path,
        locator_offset + 11,
        &mut cohort_byte,
    )?;
    cohort_byte[0] = cohort.wrapping_add(1) % COHORTS as u8;
    let rejected = patch_probe(
        &written.locators_path,
        locator_offset + 11,
        &cohort_byte,
        &probe,
    )?;
    record(&mut out, shape, mode, "locator_cohort_tamper", rejected)?;
    restorations += 1;

    let mut tag = [0u8; 2];
    read_region(&written.locators_path, locator_offset + 14, &mut tag)?;
    tag[0] ^= 0x80;
    let rejected = patch_probe(&written.locators_path, locator_offset + 14, &tag, &probe)?;
    record(&mut out, shape, mode, "locator_tag_tamper", rejected)?;
    restorations += 1;

    let mut packet = [0u8; 1];
    read_region(&written.locators_path, locator_offset + 3, &mut packet)?;
    packet[0] ^= 0x01;
    let rejected = patch_probe(&written.locators_path, locator_offset + 3, &packet, &probe)?;
    record(
        &mut out,
        shape,
        mode,
        "locator_packet_misplacement",
        rejected,
    )?;
    restorations += 1;

    let mut peer = [0u8; LOCATOR_BYTES];
    read_region(
        &written.locators_path,
        CONTROL_PEER * LOCATOR_BYTES,
        &mut peer,
    )?;
    let rejected = patch_probe(&written.locators_path, locator_offset, &peer, &probe)?;
    record(&mut out, shape, mode, "cross_page_locator_swap", rejected)?;
    restorations += 1;

    let rejected = truncate_probe(&written.pages_path, payload_offset as u64, &probe)?;
    record(&mut out, shape, mode, "truncated_packet_file", rejected)?;
    restorations += 1;

    let rejected = truncate_probe(&written.locators_path, locator_offset as u64, &probe)?;
    record(&mut out, shape, mode, "truncated_locator_file", rejected)?;
    restorations += 1;

    let after = Store::open(root, shape, mode, &written.locators_sha256)?.read(page, cohort)?;
    if !block_matches(&after.block, source, mode, page) {
        return Err(format!(
            "{} {}: restored read does not match the source page",
            shape.name(),
            mode.name()
        ));
    }
    restorations += 1;
    Ok((out, restorations))
}

pub fn packet_cohorts(layout: &Layout) -> Result<u64, String> {
    let mut covered = vec![0u8; PAGES];
    let mut packet_cohort: Vec<Option<u8>> = vec![None; layout.packets.len()];
    for block in &layout.blocks {
        if block.pages.is_empty() {
            return Err(format!("{}: empty block", layout.mode.name()));
        }
        let cohort = (block.pages[0] % COHORTS) as u8;
        for &page in &block.pages {
            if (page % COHORTS) as u8 != cohort {
                return Err(format!(
                    "{}: block mixes cohorts at page {page}",
                    layout.mode.name()
                ));
            }
            covered[page] += 1;
        }
        for index in 0..block.span as usize {
            let packet = block.packet as usize + index;
            if packet >= layout.packets.len() {
                return Err(format!(
                    "{}: block points past the packets",
                    layout.mode.name()
                ));
            }
            match packet_cohort[packet] {
                None => packet_cohort[packet] = Some(cohort),
                Some(existing) if existing == cohort => {}
                Some(_) => {
                    return Err(format!(
                        "{}: packet {packet} mixes cohorts",
                        layout.mode.name()
                    ));
                }
            }
        }
    }
    if covered.iter().any(|&count| count != 1) {
        return Err(format!(
            "{}: pages are not covered exactly once",
            layout.mode.name()
        ));
    }
    if layout
        .packets
        .iter()
        .any(|packet| packet.used > PACKET_BYTES)
    {
        return Err(format!("{}: a packet is over-filled", layout.mode.name()));
    }
    Ok(packet_cohort.len() as u64)
}

pub fn run(
    store: &Store,
    layout: &Layout,
    source: &Source,
    written: &Written,
) -> Result<Outcome, String> {
    let mode = layout.mode;
    let cohort_checks = packet_cohorts(layout)?;
    let mut pages = 0u64;
    let mut blocks = 0u64;
    let mut packets = 0u64;
    let mut max_span = 0u64;
    for page in 0..PAGES {
        let read = store.read(page, (page % COHORTS) as u8)?;
        max_span = max_span.max(read.packets);
        let slot = if mode.page_level() { 0 } else { (page / 4) % 4 };
        if read.slot != slot {
            return Err(format!(
                "{} {}: page {page} decoded at the wrong block offset",
                source.shape().name(),
                mode.name()
            ));
        }
        if !block_matches(&read.block, source, mode, page) {
            return Err(format!(
                "{} {}: page {page} read back different bytes",
                source.shape().name(),
                mode.name()
            ));
        }
        let plain = source.page(page);
        if read.block[read.slot * PAGE_BYTES..][..PAGE_BYTES] != *plain {
            return Err(format!(
                "{} {}: page {page} indexed bytes differ",
                source.shape().name(),
                mode.name()
            ));
        }
        packets += read.packets;
        pages += 1;
        if read.slot == 0 {
            blocks += 1;
        }
    }
    if packets != layout.reads() {
        return Err(format!(
            "{} {}: observed reads {packets} disagree with the layout",
            source.shape().name(),
            mode.name()
        ));
    }
    let (controls, restorations) = controls(store, written, source, mode)?;
    Ok(Outcome {
        pages,
        blocks,
        packets,
        max_span,
        restorations,
        cohort_checks,
        controls,
    })
}
