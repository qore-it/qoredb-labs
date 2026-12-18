//! D058 independent preparation and single- versus double-selection evidence.
use super::{Counters, Device, columns::Sweep, overlap::Witness};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/pair-order/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    pub volume: usize,
    pub role: usize,
    pub donors: [usize; 3],
    pub old: Option<[u64; 2]>,
    pub staged: [u64; 2],
    pub pack: usize,
    pub table: usize,
    pub root: usize,
    pub start_ns: u64,
    pub marks: Vec<(String, u64)>,
    pub ready_ns: u64,
    pub io: [u64; 2],
    pub before: Counters,
    pub after: Counters,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub mask: u8,
    pub masks: [u8; 2],
    pub banks: [u8; 2],
    pub selected_sha256: String,
    pub installed: [Option<[u64; 2]>; 2],
    pub retired: usize,
    pub start_ns: u64,
    pub marks: Vec<(String, u64)>,
    pub held_end_ns: u64,
    pub resume_ns: u64,
    pub end_ns: u64,
    pub io: [u64; 2],
    pub before: Counters,
    pub after: Counters,
    pub held: Witness,
    pub entry: Witness,
    pub serving: Witness,
    pub stale: Witness,
    pub fresh: Witness,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub workers: [Worker; 2],
    pub cuts: Vec<Cut>,
    pub total_ns: u64,
    pub sweeps: Vec<Sweep>,
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Fault {
    Donor,
    Key,
    Spare,
    Unready,
    Damage,
    LateDamage,
    Active,
    Revoked,
    Drain,
    Selector,
    Published,
    Partial,
    Serving,
}

pub const FAULTS: [Fault; 13] = [
    Fault::Donor,
    Fault::Key,
    Fault::Spare,
    Fault::Unready,
    Fault::Damage,
    Fault::LateDamage,
    Fault::Active,
    Fault::Revoked,
    Fault::Drain,
    Fault::Selector,
    Fault::Published,
    Fault::Partial,
    Fault::Serving,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub attempts: Vec<(u8, String)>,
    pub charged: [[u64; 2]; 2],
    pub marker: String,
    pub old: Witness,
    pub latest: Witness,
    pub expired: Witness,
    pub restored: Witness,
    pub rejected_pin: bool,
    pub blocked: bool,
    pub cleaned: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub shared: bool,
    pub cloned: usize,
    pub rounds: Vec<Round>,
    pub expired: Witness,
    pub restored: Witness,
    pub restart_ns: u64,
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
    pub overlap_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
