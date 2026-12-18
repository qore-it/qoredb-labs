//! D057 readback position, publication and retirement evidence.
use super::{Counters, Device, columns::Sweep, fence::Probe};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/overlap-order/v1";

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Witness {
    pub result: Probe,
    pub roles: [u64; 5],
    pub keys: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub volume: usize,
    pub role: usize,
    pub masks: [u8; 2],
    pub banks: [u8; 2],
    pub selected_sha256: String,
    pub donors: [usize; 3],
    pub pack: usize,
    pub root: usize,
    pub table: usize,
    pub retired: usize,
    pub old: Option<[u64; 2]>,
    pub staged: [u64; 2],
    pub installed: [u64; 2],
    pub marks: Vec<(String, u64)>,
    pub held_end_ns: u64,
    pub resume_ns: u64,
    pub total_ns: u64,
    pub held: Witness,
    pub entry: Witness,
    pub during: Witness,
    pub serving: Witness,
    pub stale: Witness,
    pub fresh: Witness,
    pub io_before_drain: [u64; 2],
    pub io_after_drain: [u64; 2],
    pub before: Counters,
    pub drain: Counters,
    pub after: Counters,
    pub sweeps: Vec<Sweep>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Copy, Clone)]
pub enum Fault {
    Revoked,
    BadPack,
    BadKey,
    BadRoot,
    Swap,
    Alias,
    Permission,
    Sibling,
    Selector,
    Drain,
    Published,
    Serving,
}
pub const FAULTS: [Fault; 12] = [
    Fault::Revoked,
    Fault::BadPack,
    Fault::BadKey,
    Fault::BadRoot,
    Fault::Swap,
    Fault::Alias,
    Fault::Permission,
    Fault::Sibling,
    Fault::Selector,
    Fault::Drain,
    Fault::Published,
    Fault::Serving,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub at: String,
    pub result: String,
    pub selected_sha256: String,
    pub old: Witness,
    pub expired: Witness,
    pub restored: Witness,
    pub rejected_pin: bool,
    pub blocked: bool,
    pub cleaned: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub early: bool,
    pub cloned: usize,
    pub turns: Vec<Turn>,
    pub restart_ns: u64,
    pub expired: Witness,
    pub restored: Witness,
    pub incidents: Vec<Incident>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub dense: bool,
    pub root_sha256: String,
    pub arms: Vec<Arm>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub custody_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
