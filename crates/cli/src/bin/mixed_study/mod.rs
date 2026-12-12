//! Helpers for the bounded MS01 mixed serving study.
//!
//! One process owns one writable `Store`. A deterministic virtual arrival plan
//! offers writes and pinned reads; a separate maintenance lane runs bounded
//! audit pages between owner operations. The study measures offered, attempted
//! and committed work, queue/service/completion time separately, and makes no
//! network, device, cgroup or multi-PB claim.

pub mod compare;
pub mod evidence;
pub mod exec;
pub mod fixture;
pub mod model;
pub mod options;
pub mod oracle;
pub mod runner;
pub mod stats;
pub mod study;
pub mod workspace;

use std::fmt::Write as _;

pub type Result<T> = std::result::Result<T, String>;

pub const STUDY_ID: &str = "qoredb-mixed-serving-ms01";

pub const CLASS_COUNT: usize = 6;
pub const CLASS_NAMES: [&str; CLASS_COUNT] = [
    "cut_pin",
    "write",
    "point_latest",
    "point_temporal",
    "range_page",
    "feed_catchup",
];

pub const SLOT_PIN: usize = 0;
pub const SLOT_WRITE: usize = 1;
pub const SLOT_LATEST: usize = 2;
pub const SLOT_TEMPORAL: usize = 3;
pub const SLOT_RANGE: usize = 4;
pub const SLOT_FEED: usize = 5;

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn mode_name(mode: qoredb::RecoveryMode) -> &'static str {
    match mode {
        qoredb::RecoveryMode::Scan => "scan",
        qoredb::RecoveryMode::AllocatorSnapshot => "allocator_snapshot",
    }
}

pub fn maintenance_name(on: bool) -> &'static str {
    if on {
        "maintenance_on"
    } else {
        "maintenance_off"
    }
}

pub fn cell_name(mode: qoredb::RecoveryMode, maintenance: bool) -> String {
    format!("{}_{}", mode_name(mode), maintenance_name(maintenance))
}

pub fn class_name(slot: usize) -> &'static str {
    CLASS_NAMES[slot]
}

pub fn elapsed_ns(started: std::time::Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}
