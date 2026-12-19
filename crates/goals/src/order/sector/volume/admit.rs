//! D060: reconciliation of target reservations, claims and restart debt.
use super::{Device, columns::Sweep, overlap::Witness, pair::Worker};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/admit-order/v1";
pub type Id = [u64; 2];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Control,
    Resume,
    Waiting,
    Replaced,
    Donor,
    Failed,
    Staged,
    Published,
    Serving,
}
pub const CASES: [Case; 8] = [
    Case::Resume,
    Case::Waiting,
    Case::Replaced,
    Case::Donor,
    Case::Failed,
    Case::Staged,
    Case::Published,
    Case::Serving,
];

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub volume: usize,
    pub role: usize,
    pub bank: u8,
    pub pack: Id,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attempt {
    pub result: String,
    pub marks: Vec<String>,
    pub io: [u64; 2],
    pub depth: usize,
    pub claim: Option<([Id; 2], usize, u64)>,
    pub marker: String,
    pub next: Option<String>,
    pub prior: Witness,
    pub fresh: Option<Witness>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cleanup {
    pub job: usize,
    pub result: String,
    pub marks: Vec<String>,
    pub io: [u64; 2],
    pub depth: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Episode {
    pub case: Case,
    pub workers: Vec<Worker>,
    pub attempts: Vec<Attempt>,
    pub conflict: String,
    pub third: String,
    pub peak: Vec<Slot>,
    pub cleanups: Vec<Cleanup>,
    pub changed: Option<Id>,
    pub fourth: String,
    pub debt: Vec<Slot>,
    pub narrow_refused: bool,
    pub wrong_pin: bool,
    pub expired: Witness,
    pub stale_ticket: String,
    pub blocked: String,
    pub recovered: usize,
    pub repeated: usize,
    pub restored: Witness,
    pub selected: String,
    pub installed: Vec<Id>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub policy: String,
    pub cloned: usize,
    pub episodes: Vec<Episode>,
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
    pub retire_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
