//! Prices of compact, closed, multi-window histories.
use super::{wave::Shape, *};

pub const COHORTS: usize = 64;
pub const SCHEMA: &str = "qoredb-reference/value-order/v1";
pub const WIDTHS: [usize; 3] = [1, 8, 64];
pub const EPOCH: u64 = 8;
pub const SCAN_SCHEMA: &str = "qoredb-reference/scan-values/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scans {
    pub schema: String,
    pub binary_sha256: String,
    pub source_sha256: String,
    pub qualification: String,
    pub passes: Vec<Pass>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    pub root_sha256: String,
    pub omitted: u8,
    pub elapsed_ns: u64,
    pub pages: [u64; 6],
    pub missing_pages: u64,
    pub root_bytes: u64,
    pub values_sha256: String,
}

pub fn text(c: usize, i: u8, key: u8) -> String {
    let mut raw = payload(i.wrapping_add((c * 29) as u8), key, 472);
    raw.replace_range(..6, &format!("{:06}", 100 + 24 * c + usize::from(i)));
    raw
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Dense,
    Aligned,
    Slack,
}
pub const LAYOUTS: [Layout; 3] = [Layout::Dense, Layout::Aligned, Layout::Slack];

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub domain: [u8; 16],
    pub head: String,
    pub feeds: Vec<String>,
    pub points_sha256: String,
    pub retries_sha256: String,
    pub source_sha256: String,
    pub elapsed_ns: u64,
    pub reopen_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub profile: String,
    pub binary_sha256: String,
    pub mount_sha256: String,
    pub histories: Vec<History>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub shape: Shape,
    pub source: Source,
    pub layouts: Vec<Arm>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub layout: Layout,
    pub cohorts: usize,
    pub k: usize,
    pub build_ns: u64,
    pub cases: Vec<Case>,
    pub replacement: Replacement,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    pub damaged_sha256: String,
    pub repaired_sha256: String,
    pub cloned: bool,
    pub written: u64,
    pub checked: u64,
    pub elapsed_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub root_sha256: String,
    pub install_ns: u64,
    pub ready_ns: u64,
    pub recovered_ns: u64,
    pub rows_sha256: String,
    pub restored_sha256: String,
    pub sweeps: Vec<Sweep>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bill {
    pub requests: u64,
    pub physical: u64,
    pub roles: [u64; 6],
    pub credited: u64,
    pub scrubbed: u64,
    pub unavailable: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    pub bill: Bill,
    pub values_sha256: String,
    pub read_ns: u64,
    pub scrub_ns: u64,
}
