//! Helpers for the matched recovery study.

pub mod child;
pub mod controls;
pub mod options;
pub mod oracle;
pub mod report;
pub mod root;
pub mod runner;
pub mod study;
pub mod workload;

use std::fmt::Write as _;

pub type Result<T> = std::result::Result<T, String>;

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

pub fn parse_mode(raw: &str) -> Result<qoredb::RecoveryMode> {
    match raw {
        "scan" => Ok(qoredb::RecoveryMode::Scan),
        "allocator-snapshot" | "allocator_snapshot" => Ok(qoredb::RecoveryMode::AllocatorSnapshot),
        other => Err(format!(
            "unknown recovery mode {other:?}; use scan or allocator-snapshot"
        )),
    }
}
