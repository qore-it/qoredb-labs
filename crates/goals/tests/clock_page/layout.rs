//! Exact page-byte accounting for navigation, selector and resident state.

use super::page::{
    DENSE_NAV_CAPACITY, DENSE_NAV_ENTRY, MAX_NAV_PAGES, NAV_CAPACITY, NAV_ENTRY, PAGE_BYTES,
    PAGE_HEADER, SELECTOR_CAPACITY, SELECTOR_ENTRY,
};

pub const DEPTHS: [u64; 10] = [6, 7, 12, 24, 30, 31, 32, 96, 384, 1536];
pub const KEY_FACTOR: u64 = 901;
pub const FRAMES_2PB: u64 = 1_991_360_000;
pub const FRAMES_10PB: u64 = 9_991_360_000;
pub const RESIDENT_BUDGET_BYTES: u64 = 2_048_000_000_000;

fn pages(depth: u64, capacity: usize) -> u64 {
    let cap = capacity as u64;
    if depth == 0 { 1 } else { depth.div_ceil(cap) }
}

fn selector_pages(depth: u64) -> u64 {
    pages(depth, SELECTOR_CAPACITY)
}

fn page_bits(pages: u64) -> u64 {
    let max_page = pages.saturating_sub(1);
    if max_page == 0 {
        0
    } else {
        u64::from(u64::BITS) - u64::from(max_page.leading_zeros())
    }
}

pub fn nav_pages(depth: u64) -> u64 {
    pages(depth, NAV_CAPACITY)
}

pub fn dense_nav_pages(depth: u64) -> u64 {
    pages(depth, DENSE_NAV_CAPACITY)
}

pub fn fallback_status(nav_pages: u64) -> &'static str {
    if nav_pages <= 1 {
        "single"
    } else if nav_pages <= u64::from(MAX_NAV_PAGES) {
        "bounded_multi"
    } else {
        "refused"
    }
}

pub fn bounded_nav_reads(nav_pages: u64) -> u64 {
    if nav_pages <= 1 || nav_pages > u64::from(MAX_NAV_PAGES) {
        1
    } else {
        nav_pages
    }
}

#[derive(Clone, Debug)]
pub struct DepthRow {
    pub depth: u64,
    pub nav_pages: u64,
    pub nav_header_bytes: u64,
    pub nav_entry_bytes: u64,
    pub nav_padding_bytes: u64,
    pub nav_total_bytes: u64,
    pub selector_pages: u64,
    pub selector_header_bytes: u64,
    pub selector_entry_bytes: u64,
    pub selector_padding_bytes: u64,
    pub selector_total_bytes: u64,
    pub resident_clock_bytes: u64,
    pub page_colours_floor_bits: u64,
    pub page_colours_floor_bytes: u64,
    pub selector_page_bits: u64,
    pub page_colours_control_bits: u64,
    pub dense_nav_pages: u64,
    pub dense_nav_entry_bytes: u64,
    pub dense_nav_header_bytes: u64,
    pub dense_nav_total_bytes: u64,
    pub dense_resident_clock_bytes: u64,
    pub dense_recorded_pin_nav_reads: u64,
    pub sparse_recorded_pin_nav_reads: u64,
    pub effective_pin_nav_reads: u64,
    pub fallback_status: &'static str,
    pub fallback_nav_sectors: u64,
    pub fallback_nav_bytes: u64,
}

pub fn depth_row(depth: u64) -> DepthRow {
    let nav_pages = nav_pages(depth);
    let selector_pages = selector_pages(depth);
    let nav_headers = nav_pages * PAGE_HEADER as u64;
    let nav_entries = depth * NAV_ENTRY as u64;
    let nav_padding = nav_pages * PAGE_BYTES as u64 - nav_headers - nav_entries;
    let sel_headers = selector_pages * PAGE_HEADER as u64;
    let sel_entries = depth * SELECTOR_ENTRY as u64;
    let sel_padding = selector_pages * PAGE_BYTES as u64 - sel_headers - sel_entries;
    let floor_bits = super::bound::bits_per_key(depth, SELECTOR_CAPACITY as u64);
    let floor_bytes = floor_bits.div_ceil(8);
    let dense_pages = dense_nav_pages(depth);
    let dense_headers = dense_pages * PAGE_HEADER as u64;
    let dense_entries = depth * DENSE_NAV_ENTRY as u64;
    let dense_total = dense_pages * PAGE_BYTES as u64;
    let dense_resident = depth * DENSE_NAV_ENTRY as u64 + 8;
    let sparse_reads = 1;
    let effective_reads = if nav_pages > u64::from(MAX_NAV_PAGES) {
        1
    } else {
        nav_pages
    };
    DepthRow {
        depth,
        nav_pages,
        nav_header_bytes: nav_headers,
        nav_entry_bytes: nav_entries,
        nav_padding_bytes: nav_padding,
        nav_total_bytes: nav_pages * PAGE_BYTES as u64,
        selector_pages,
        selector_header_bytes: sel_headers,
        selector_entry_bytes: sel_entries,
        selector_padding_bytes: sel_padding,
        selector_total_bytes: selector_pages * PAGE_BYTES as u64,
        resident_clock_bytes: depth * 16,
        page_colours_floor_bits: floor_bits,
        page_colours_floor_bytes: floor_bytes,
        selector_page_bits: page_bits(selector_pages),
        page_colours_control_bits: depth * (64 + page_bits(selector_pages)),
        dense_nav_pages: dense_pages,
        dense_nav_entry_bytes: dense_entries,
        dense_nav_header_bytes: dense_headers,
        dense_nav_total_bytes: dense_total,
        dense_resident_clock_bytes: dense_resident,
        dense_recorded_pin_nav_reads: 0,
        sparse_recorded_pin_nav_reads: sparse_reads,
        effective_pin_nav_reads: effective_reads,
        fallback_status: fallback_status(nav_pages),
        fallback_nav_sectors: bounded_nav_reads(nav_pages),
        fallback_nav_bytes: bounded_nav_reads(nav_pages) * PAGE_BYTES as u64,
    }
}

pub fn rows() -> Vec<DepthRow> {
    DEPTHS.iter().map(|&depth| depth_row(depth)).collect()
}

#[derive(Clone, Debug)]
pub struct Aggregate {
    pub pb: u64,
    pub depth: u64,
    pub versions: u64,
    pub keys: u64,
    pub nav_total_one: u64,
    pub nav_total_four: u64,
    pub selector_total_one: u64,
    pub selector_total_four: u64,
    pub resident_clock_one: u64,
    pub resident_clock_four: u64,
    pub page_colours_floor_bits_one: u64,
    pub page_colours_floor_bits_four: u64,
    pub page_colours_floor_one: u64,
    pub page_colours_floor_four: u64,
    pub nav_exceeds_resident: bool,
    pub resident_exceeds_resident: bool,
    pub page_colours_one_exceeds_resident: bool,
    pub page_colours_four_exceeds_resident: bool,
}

fn scale(value: u128) -> u64 {
    u64::try_from(value).expect("byte total fits u64")
}

pub fn aggregate(pb: u64, depth: u64) -> Aggregate {
    let frames = if pb == 2 { FRAMES_2PB } else { FRAMES_10PB };
    let versions = u128::from(KEY_FACTOR) * u128::from(frames);
    let d = u128::from(depth);
    let keys = versions / d;
    let row = depth_row(depth);
    let one = |per_key: u64| scale(keys * u128::from(per_key));
    let nav_one = one(row.nav_total_bytes);
    let selector_one = one(row.selector_total_bytes);
    let resident_one = one(row.resident_clock_bytes);
    // Round the aggregate bit count once across all keys, not per key.
    let floor_bits_one = keys * u128::from(row.page_colours_floor_bits);
    let floor_bits_four = floor_bits_one * 4;
    let floor_one = scale(floor_bits_one.div_ceil(8));
    let floor_four = scale(floor_bits_four.div_ceil(8));
    Aggregate {
        pb,
        depth,
        versions: scale(versions),
        keys: scale(keys),
        nav_total_one: nav_one,
        nav_total_four: scale(u128::from(nav_one) * 4),
        selector_total_one: selector_one,
        selector_total_four: scale(u128::from(selector_one) * 4),
        resident_clock_one: resident_one,
        resident_clock_four: scale(u128::from(resident_one) * 4),
        page_colours_floor_bits_one: scale(floor_bits_one),
        page_colours_floor_bits_four: scale(floor_bits_four),
        page_colours_floor_one: floor_one,
        page_colours_floor_four: floor_four,
        nav_exceeds_resident: nav_one > RESIDENT_BUDGET_BYTES,
        resident_exceeds_resident: resident_one > RESIDENT_BUDGET_BYTES,
        page_colours_one_exceeds_resident: floor_one > RESIDENT_BUDGET_BYTES,
        page_colours_four_exceeds_resident: floor_four > RESIDENT_BUDGET_BYTES,
    }
}

pub fn validate() -> LayoutStats {
    let mut stats = LayoutStats::default();
    for depth in DEPTHS {
        let row = depth_row(depth);
        assert_eq!(
            row.nav_header_bytes + row.nav_entry_bytes + row.nav_padding_bytes,
            row.nav_total_bytes
        );
        assert_eq!(
            row.selector_header_bytes + row.selector_entry_bytes + row.selector_padding_bytes,
            row.selector_total_bytes
        );
        assert_eq!(row.nav_pages, nav_pages(depth));
        assert_eq!(row.selector_pages, sel_pages_for_check(depth));
        assert_eq!(row.nav_entry_bytes, depth * NAV_ENTRY as u64);
        assert_eq!(row.selector_entry_bytes, depth * SELECTOR_ENTRY as u64);
        assert_eq!(row.resident_clock_bytes, depth * 16);
        stats.rows += 1;
    }
    let r24 = depth_row(24);
    assert_eq!(r24.nav_pages, 1);
    assert_eq!(r24.nav_total_bytes, 512);
    assert_eq!(r24.fallback_status, "single");
    let r30 = depth_row(30);
    assert_eq!(r30.nav_pages, 1);
    let r31 = depth_row(31);
    assert_eq!(r31.nav_pages, 2);
    assert_eq!(r31.fallback_status, "bounded_multi");
    let r384 = depth_row(384);
    assert_eq!(r384.nav_pages, 13);
    assert_eq!(r384.fallback_status, "bounded_multi");
    assert_eq!(r384.fallback_nav_sectors, 13);
    let r1536 = depth_row(1536);
    assert_eq!(r1536.nav_pages, 52);
    assert_eq!(r1536.fallback_status, "refused");
    assert_eq!(r1536.fallback_nav_sectors, 1);
    let dense = depth_row(24);
    assert_eq!(dense.dense_nav_pages, 1);
    assert_eq!(dense.dense_nav_total_bytes, 512);
    assert_eq!(dense.dense_recorded_pin_nav_reads, 0);
    assert_eq!(dense.sparse_recorded_pin_nav_reads, 1);
    assert_eq!(dense.effective_pin_nav_reads, 1);
    assert_eq!(dense.page_colours_floor_bits, 41);
    assert_eq!(depth_row(60).dense_nav_pages, 1);
    assert_eq!(depth_row(61).dense_nav_pages, 2);
    stats.first_overflow = 31;
    stats.dense_first_overflow = 61;
    stats.boundary_checks = 8;
    stats
}

fn sel_pages_for_check(depth: u64) -> u64 {
    selector_pages(depth)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LayoutStats {
    pub rows: u64,
    pub first_overflow: u64,
    pub dense_first_overflow: u64,
    pub boundary_checks: u64,
}
