//! Deterministic JSON report for the Topology 019 physical page probe.

use serde::Serialize;

use crate::physical::{GUARD_BYTES, LOCATOR_BYTES, PACKET_BYTES, Written};
use crate::plan::Plan;
use crate::scheme::{GROUP_BYTES, GROUP_PAGES, Layout, MODES, Mode};
use crate::shapes::{COHORTS, PAGE_BYTES, PAGES, SHAPES, Source};
use crate::verify::{Control, Outcome};
use qoredb::MIN_COMPRESSION_BYTES;

#[derive(Serialize)]
pub struct Constants {
    pub page_bytes: u64,
    pub pages_per_shape: u64,
    pub cohorts: u64,
    pub packet_bytes: u64,
    pub guard_bytes: u64,
    pub locator_bytes: u64,
    pub group_pages: u64,
    pub group_plain_bytes: u64,
    pub min_compression_bytes: u64,
    pub savings_rule: &'static str,
    pub generation: &'static str,
    pub locator_layout: &'static str,
    pub guard_layout: &'static str,
    pub packing_rule: &'static str,
    pub group_rule: &'static str,
    pub read_rule: &'static str,
    pub stored_rule: &'static str,
    pub lookup_rule: &'static str,
    pub guard_read_rule: &'static str,
}

pub fn constants(plan: &Plan) -> Constants {
    Constants {
        page_bytes: PAGE_BYTES as u64,
        pages_per_shape: plan.pages_per_shape as u64,
        cohorts: plan.cohorts as u64,
        packet_bytes: plan.packet_bytes as u64,
        guard_bytes: plan.guard_bytes as u64,
        locator_bytes: plan.locator_bytes as u64,
        group_pages: GROUP_PAGES as u64,
        group_plain_bytes: GROUP_BYTES as u64,
        min_compression_bytes: MIN_COMPRESSION_BYTES as u64,
        savings_rule: "qoredb-min-compression-savings-v1 (256.max(plain/20) bytes saved)",
        generation: "splitmix64 opaque pages; fixed log record template; Blend by groups of four; Shift first quarter log",
        locator_layout: "16B: packet u32|offset u16|length u16|plain u16|codec u8|cohort u8|span u8|flags u8|tag u16",
        guard_layout: "64B: packet u64|cohort u8|mode u8|pad u16|sha256 32B|pad 20B over shape,mode,packet,cohort,payload",
        packing_rule: "per-cohort first-fit-decreasing by stored length desc, ties by page id asc, capacity one 4096B packet",
        group_rule: "four same-cohort pages per independent LZ4 block; each block owns ceil(bytes/4096) whole packets, no inter-block sharing",
        read_rule: "pin the 16 KiB locator table by externally committed SHA-256 on open, visit every page once, read its entire independent block",
        stored_rule: "stored_bytes = packets*(4096+64) + pages*16, tail waste charged per whole packet",
        lookup_rule: "read_bytes is packet bytes only; read_bytes_with_lookup adds the 16B locator per page",
        guard_read_rule: "guards are contiguous with their payload (one 4160B read returns both); read_bytes_separate_guard additionally charges a whole extra 4096B guard read per backing packet",
    }
}

#[derive(Serialize)]
pub struct ShapeRow {
    pub name: &'static str,
    pub pages: u64,
    pub page_bytes: u64,
    pub bytes: u64,
    pub sha256: String,
    pub log_pages: u64,
    pub opaque_pages: u64,
    pub cohort_pages: [u64; COHORTS],
}

pub fn shape_row(source: &Source) -> ShapeRow {
    let shape = source.shape();
    let mut cohort_pages = [0u64; COHORTS];
    for page in 0..PAGES {
        cohort_pages[page % COHORTS] += 1;
    }
    ShapeRow {
        name: shape.name(),
        pages: PAGES as u64,
        page_bytes: PAGE_BYTES as u64,
        bytes: (PAGES * PAGE_BYTES) as u64,
        sha256: source.sha256(),
        log_pages: source.log_pages() as u64,
        opaque_pages: (PAGES - source.log_pages()) as u64,
        cohort_pages,
    }
}

#[derive(Serialize)]
pub struct Row {
    pub shape: &'static str,
    pub mode: &'static str,
    pub pages: u64,
    pub units: u64,
    pub unit_plain_bytes: u64,
    pub packets: u64,
    pub reads: u64,
    pub max_packets_per_lookup: u64,
    pub stored_bytes: u64,
    pub read_bytes: u64,
    pub read_bytes_with_lookup: u64,
    pub read_bytes_separate_guard: u64,
    pub payload_capacity_bytes: u64,
    pub used_bytes: u64,
    pub tail_waste_bytes: u64,
    pub guard_bytes: u64,
    pub locator_bytes: u64,
    pub codec: &'static str,
    pub lz4_blocks: u64,
    pub lz4_bytes: u64,
    pub raw_fallback_blocks: u64,
    pub cohort_packets: [u64; COHORTS],
    pub page_length_min: u32,
    pub page_length_max: u32,
    pub pages_file_sha256: String,
    pub locators_file_sha256: String,
    pub verified_pages: u64,
    pub verified_blocks: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_lengths: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_packets: Option<Vec<u16>>,
}

fn codec_name(lz4_blocks: u64, raw_blocks: u64) -> &'static str {
    if lz4_blocks == 0 {
        "raw"
    } else if raw_blocks == 0 {
        "lz4"
    } else {
        "mixed"
    }
}

pub fn row(
    source: &Source,
    mode: Mode,
    layout: &Layout,
    outcome: &Outcome,
    written: &Written,
) -> Row {
    let packets = layout.packets.len() as u64;
    let payload_capacity = packets * PACKET_BYTES as u64;
    let used = layout.used_bytes();
    let lz4_blocks = layout.lz4_blocks() as u64;
    let mut raw_blocks = layout.raw_blocks() as u64;
    if mode == Mode::Raw {
        raw_blocks = 0;
    }
    let lengths = layout.page_lengths();
    let page_length_min = lengths.iter().copied().min().unwrap_or(0);
    let page_length_max = lengths.iter().copied().max().unwrap_or(0);
    Row {
        shape: source.shape().name(),
        mode: mode.name(),
        pages: PAGES as u64,
        units: layout.blocks.len() as u64,
        unit_plain_bytes: if mode.page_level() {
            PAGE_BYTES as u64
        } else {
            GROUP_BYTES as u64
        },
        packets,
        reads: outcome.packets,
        max_packets_per_lookup: outcome.max_span,
        stored_bytes: payload_capacity
            + packets * GUARD_BYTES as u64
            + PAGES as u64 * LOCATOR_BYTES as u64,
        read_bytes: outcome.packets * (PACKET_BYTES + GUARD_BYTES) as u64,
        read_bytes_with_lookup: outcome.packets * (PACKET_BYTES + GUARD_BYTES) as u64
            + PAGES as u64 * LOCATOR_BYTES as u64,
        read_bytes_separate_guard: outcome.packets * (PACKET_BYTES + GUARD_BYTES) as u64
            + outcome.packets * PACKET_BYTES as u64
            + PAGES as u64 * LOCATOR_BYTES as u64,
        payload_capacity_bytes: payload_capacity,
        used_bytes: used,
        tail_waste_bytes: payload_capacity - used,
        guard_bytes: packets * GUARD_BYTES as u64,
        locator_bytes: PAGES as u64 * LOCATOR_BYTES as u64,
        codec: codec_name(lz4_blocks, raw_blocks),
        lz4_blocks,
        lz4_bytes: layout.lz4_bytes(),
        raw_fallback_blocks: raw_blocks,
        cohort_packets: layout.cohort_packets(),
        page_length_min,
        page_length_max,
        pages_file_sha256: written.pages_sha256.clone(),
        locators_file_sha256: written.locators_sha256.clone(),
        verified_pages: outcome.pages,
        verified_blocks: outcome.blocks,
        lengths: (mode == Mode::Single || mode == Mode::Packed).then_some(lengths),
        block_lengths: (mode == Mode::Group4).then(|| layout.block_lengths()),
        block_packets: (mode == Mode::Group4).then(|| layout.block_packets()),
    }
}

#[derive(Serialize)]
pub struct Compare {
    pub shape: &'static str,
    pub mode: &'static str,
    pub packets: u64,
    pub stored_bytes: u64,
    pub reads: u64,
    pub stored_ppm_of_raw: u64,
    pub read_ppm_of_raw: u64,
    pub packets_ppm_of_raw: u64,
}

fn ppm(value: u64, base: u64) -> u64 {
    if base == 0 {
        return 0;
    }
    value.saturating_mul(1_000_000) / base
}

pub fn comparison(rows: &[Row]) -> Vec<Compare> {
    let mut out = Vec::with_capacity(SHAPES.len() * MODES.len());
    for shape in SHAPES {
        let raw = rows
            .iter()
            .find(|row| row.shape == shape.name() && row.mode == Mode::Raw.name())
            .expect("raw row exists for every shape");
        for mode in MODES {
            let row = rows
                .iter()
                .find(|row| row.shape == shape.name() && row.mode == mode.name())
                .expect("every mode row exists");
            out.push(Compare {
                shape: shape.name(),
                mode: mode.name(),
                packets: row.packets,
                stored_bytes: row.stored_bytes,
                reads: row.reads,
                stored_ppm_of_raw: ppm(row.stored_bytes, raw.stored_bytes),
                read_ppm_of_raw: ppm(row.reads, raw.reads),
                packets_ppm_of_raw: ppm(row.packets, raw.packets),
            });
        }
    }
    out
}

#[derive(Serialize, Default)]
pub struct Verification {
    pub pages_read: u64,
    pub blocks_decoded: u64,
    pub packets_read: u64,
    pub max_packets_per_lookup: u64,
    pub cohort_isolation_packets: u64,
    pub restoration_checks: u64,
    pub rejected_controls: u64,
    pub files_reopened: bool,
    pub exact_source_equality: bool,
}

impl Verification {
    pub fn add(&mut self, outcome: &Outcome) {
        self.pages_read += outcome.pages;
        self.blocks_decoded += outcome.blocks;
        self.packets_read += outcome.packets;
        self.max_packets_per_lookup = self.max_packets_per_lookup.max(outcome.max_span);
        self.cohort_isolation_packets += outcome.cohort_checks;
        self.restoration_checks += outcome.restorations;
        self.rejected_controls += outcome.controls.len() as u64;
        self.files_reopened = true;
        self.exact_source_equality = true;
    }
}

#[derive(Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub task: String,
    pub failure_family: String,
    pub qualification_evidence: bool,
    pub plan_sha256: String,
    pub plan_frozen_sha256: &'static str,
    pub plan_frozen: bool,
    pub protocol_sha256: String,
    pub constants: Constants,
    pub shapes: Vec<ShapeRow>,
    pub rows: Vec<Row>,
    pub comparison: Vec<Compare>,
    pub verification: Verification,
    pub controls: Vec<Control>,
}
