//! Direct I/O evidence. Device counters are cumulative, shared and not media telemetry.
use super::{wave::Shape, *};

pub const SCHEMA: &str = "qoredb-reference/sector-order/v1";
pub const EPOCH: u64 = 9;

pub mod projection;
pub mod volume;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub enum Probe {
    Exact,
    Latest,
    Effective,
    Repeat,
}
pub const MODES: [Probe; 4] = [Probe::Exact, Probe::Latest, Probe::Effective, Probe::Repeat];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub major: u32,
    pub minor: u32,
    pub logical: u64,
    pub physical: u64,
    pub minimum: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counters {
    pub task_bytes: u64,
    pub task_syscr: u64,
    pub layers: Vec<Count>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Count {
    pub requests: u64,
    pub sectors: u64,
}

#[derive(Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bill {
    pub data: [u64; 5],
    pub routes: u64,
    pub cached_sectors: u64,
    pub credited_sectors: u64,
    pub scrub_reads: u64,
    pub scrub_bytes: u64,
    pub missing_bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    pub probe: Probe,
    pub width: usize,
    pub requests: usize,
    pub hits: usize,
    pub answers_sha256: String,
    pub bill: Bill,
    pub before: Counters,
    pub after: Counters,
    pub finished: Counters,
    pub read_ns: u64,
    pub scrub_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acquisition {
    pub missing: u8,
    pub memory: u32,
    pub offset: u32,
    pub read: u32,
    pub source_sha256: String,
    pub elapsed_ns: u64,
    pub passes: Vec<Pass>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub shape: Shape,
    pub k: usize,
    pub root_sha256: String,
    pub install_ns: u64,
    pub build_ns: u64,
    pub acquisitions: Vec<Acquisition>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub profile: String,
    pub binary_sha256: String,
    pub value_sha256: String,
    pub device: Device,
    pub arms: Vec<Arm>,
}
