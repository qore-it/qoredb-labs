//! D059 selector, credit lifetime and reclamation evidence.
use super::Device;
use super::{
    columns::Sweep,
    overlap::Witness,
    pair::{Cut, Worker},
};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/retire-order/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cleanup {
    pub start_ns: u64,
    pub marks: Vec<(String, u64)>,
    pub done_ns: u64,
    pub io: [u64; 2],
    pub removed: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub begin_ns: u64,
    pub workers: [Worker; 2],
    pub cut: Cut,
    pub packs: [[u64; 2]; 2],
    pub bytes: u64,
    pub depth: usize,
    pub free_ns: u64,
    pub cleanup: Cleanup,
    pub replay: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub events: Vec<Event>,
    pub total_ns: u64,
    pub outstanding: usize,
    pub sweeps: Vec<Sweep>,
}

#[derive(Serialize, Deserialize, Copy, Clone, Eq, PartialEq, Debug)]
pub enum Fault {
    Held,
    AfterOne,
    Replay,
    Revoke,
    Swap,
    Alias,
    Partial,
    PartialAfter,
    Draining,
    Published,
    Serving,
    Marker,
}
pub const FAULTS: [Fault; 12] = [
    Fault::Held,
    Fault::AfterOne,
    Fault::Replay,
    Fault::Revoke,
    Fault::Swap,
    Fault::Alias,
    Fault::Partial,
    Fault::PartialAfter,
    Fault::Draining,
    Fault::Published,
    Fault::Serving,
    Fault::Marker,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub charged: Vec<[u64; 2]>,
    pub markers: Vec<String>,
    pub trace: Vec<(String, u64)>,
    pub depths: Vec<usize>,
    pub reused: Vec<[u64; 2]>,
    pub old: Witness,
    pub live: Witness,
    pub wrong_pin: bool,
    pub expired: Witness,
    pub stale_ticket: String,
    pub blocked: bool,
    pub recovered: usize,
    pub restored: Witness,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub queued: bool,
    pub cloned: usize,
    pub windows: Vec<Window>,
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
    pub pair_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
