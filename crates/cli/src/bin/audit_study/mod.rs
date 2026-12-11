//! Helpers for the paired SQL-free audit-worker study.
//!
//! One process owns one writable `Store`. A time-scheduled foreground plan
//! offers writes, pinned points, bounded range pages and durable feed pages.
//! The same audit lease is either driven inline between foreground operations
//! or handed to the optional background `AuditLane`. The study reports client
//! completion latency and the audit state at the end of the foreground window
//! before any drain, and makes no device, SLO or production claim.

mod cell_report;
pub mod client;
pub mod diag;
mod diag_controls;
pub mod evidence;
pub mod fixture;
pub mod lane;
pub mod load;
pub mod options;
pub mod oracle;
pub mod runner;
pub mod stats;
pub mod study;
pub mod sync_load;
mod sync_load_controls;
pub mod telemetry;
pub mod workspace;

use std::fmt::Write as _;

use qoredb::RecoveryMode;

pub type Result<T> = std::result::Result<T, String>;

pub const SCHEMA: &str = "qoredb-audit-study/v1";
pub const DIAG_SCHEMA: &str = "qoredb-write-study/v1";
pub const SYNC_LOAD_SCHEMA: &str = "qoredb-sync-load-study/v1";
pub const ORACLE_GUARD: &str = "qoredb-audit-oracle/v1";
pub const CLAIM: &str = "none";
pub const OPS_PER_CYCLE: u64 = 4;

pub const SYNC_LOAD_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const SYNC_LOAD_OP_BYTES: u64 = 256 * 1024;
pub const SYNC_LOAD_INTERVAL_US: u64 = 8_000;
pub const SYNC_LOAD_MAX_OFFERS: u64 = 2_048;

pub const SLOT_WRITE: usize = 0;
pub const SLOT_POINT: usize = 1;
pub const SLOT_RANGE: usize = 2;
pub const SLOT_FEED: usize = 3;
pub const CLIENT_CLASSES: [&str; OPS_PER_CYCLE as usize] =
    ["write", "point_latest", "range_page", "feed_page"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaneKind {
    Inline,
    Separate,
    Off,
}

pub fn mode_name(mode: RecoveryMode) -> &'static str {
    match mode {
        RecoveryMode::Scan => "scan",
        RecoveryMode::AllocatorSnapshot => "allocator_snapshot",
    }
}

pub fn lane_name(lane: LaneKind) -> &'static str {
    match lane {
        LaneKind::Inline => "inline",
        LaneKind::Separate => "separate",
        LaneKind::Off => "off",
    }
}

pub fn cell_name(mode: RecoveryMode, lane: LaneKind) -> String {
    format!("{}_{}", mode_name(mode), lane_name(lane))
}

pub fn class_name(slot: usize) -> &'static str {
    CLIENT_CLASSES[slot]
}

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn elapsed_ns(started: std::time::Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

pub fn duration_ns(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

/// Coarse SystemTime stamp for aligning a separate traced control.
pub fn unix_ns() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
}

/// Coarse diagnostic only: SystemTime span minus the monotonic window span.
/// It never feeds the horizon, ACK, sample or debt math.
pub fn unix_minus_monotonic(
    start: Option<u64>,
    end: Option<u64>,
    monotonic_ns: u64,
) -> Option<i64> {
    let (start, end) = start.zip(end)?;
    let unix_span = i128::from(end.saturating_sub(start));
    let delta = unix_span - i128::from(monotonic_ns);
    Some(i64::try_from(delta).unwrap_or(if delta.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    }))
}
