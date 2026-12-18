//! D056 post-sync pack repair and live readback transfer.
use super::{Counters, Device, columns::Sweep, fence::Probe};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/custody-order/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub before: Counters,
    pub after: Counters,
    pub elapsed_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub full: bool,
    pub adaptive: bool,
    pub volume: usize,
    pub role: usize,
    pub initial: [u8; 2],
    pub selected: [u8; 2],
    pub donors: [usize; 3],
    pub old: Option<[u64; 2]>,
    pub staged: [u64; 2],
    pub verified: [u64; 2],
    pub installed: [u64; 2],
    pub pack_sha256: String,
    pub stage_bytes: usize,
    pub root_bytes: usize,
    pub read_bytes: [usize; 6],
    pub build: Window,
    pub stage_ns: u64,
    pub isolate_ns: u64,
    pub rename_ns: u64,
    pub readback: Window,
    pub install: Window,
    pub pause_ns: u64,
    pub watches: [usize; 2],
    pub before: Probe,
    pub paused: Probe,
    pub stale: Probe,
    pub current: Probe,
    pub sweeps: Vec<Sweep>,
    pub restart_ns: u64,
    pub expired: Probe,
    pub restored: Probe,
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Revoked,
    Donor,
    Spare,
    Key,
    Root,
    BadPack,
    Swap,
    Alias,
    Overwrite,
    Unlink,
    Sibling,
    Interrupt,
}
pub const FAULTS: [Fault; 12] = [
    Fault::Revoked,
    Fault::Donor,
    Fault::Spare,
    Fault::Key,
    Fault::Root,
    Fault::BadPack,
    Fault::Swap,
    Fault::Alias,
    Fault::Overwrite,
    Fault::Unlink,
    Fault::Sibling,
    Fault::Interrupt,
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub readback: bool,
    pub result: String,
    pub concurrent: Probe,
    pub after: Probe,
    pub changed_sha256: String,
    pub restored: Probe,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub dense: bool,
    pub root_sha256: String,
    pub cloned: usize,
    pub transfers: Vec<Transfer>,
    pub incidents: Vec<Incident>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub fence_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
