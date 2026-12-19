//! D061: selection progress relative to the peer's first physical read.
use super::{
    Device,
    columns::Sweep,
    overlap::Witness,
    pair::{Cut, Worker},
    retire::Cleanup,
};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/readback-order/v1";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArmKind {
    Held,
    Pinned,
    Wave,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payment {
    pub packs: Vec<[u64; 2]>,
    pub bytes: u64,
    pub depth: usize,
    pub cleanup: Cleanup,
    pub replay: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub forced: bool,
    pub release_ns: Option<u64>,
    pub workers: [Worker; 2],
    pub cuts: Vec<Cut>,
    pub payments: Vec<Payment>,
    pub free_ns: u64,
    pub total_ns: u64,
    pub remaining: usize,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Standby,
    Donor,
    Revoke,
    Staged,
    Published,
    Serving,
}
pub const FAULTS: [Fault; 6] = [
    Fault::Standby,
    Fault::Donor,
    Fault::Revoke,
    Fault::Staged,
    Fault::Published,
    Fault::Serving,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub trace: Vec<(String, u64)>,
    pub io: [[u64; 2]; 3],
    pub peer: String,
    pub first: String,
    pub retry: Option<String>,
    pub selected: String,
    pub next: Option<String>,
    pub old: Witness,
    pub current: Witness,
    pub stale_ticket: Option<String>,
    pub wrong_pin: bool,
    pub expired: Witness,
    pub blocked: bool,
    pub recovered: usize,
    pub restored: Witness,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub kind: ArmKind,
    pub cloned: usize,
    pub rounds: Vec<Round>,
    pub incidents: Vec<Incident>,
    pub expired: Witness,
    pub restored: Witness,
    pub sweeps: Vec<Sweep>,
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
    pub admit_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
