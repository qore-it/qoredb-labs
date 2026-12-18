//! D055 holder-control evidence over an exact copy of the retained D054 chain.
use super::{Device, columns::Sweep};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/fence-order/v1";

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub watches: u64,
    pub instances: u64,
    pub queue: u64,
    pub files: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub owner_first: bool,
    pub walk: Sweep,
    pub fenced: Sweep,
    pub observations: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub adaptive: bool,
    pub missing: [u8; 2],
    pub watches: usize,
    pub walk_ns: u64,
    pub owner_ns: u64,
    pub pairs: Vec<Pair>,
}

#[derive(Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Fault {
    Overwrite,
    Unlink,
    Permission,
    Swap,
    Move,
    Alias,
    WatchLoss,
    Interrupted,
    BadRenewal,
    Sibling,
    Renew,
    Revoke,
}
pub const FAULTS: [Fault; 12] = [
    Fault::Overwrite,
    Fault::Unlink,
    Fault::Permission,
    Fault::Swap,
    Fault::Move,
    Fault::Alias,
    Fault::WatchLoss,
    Fault::Interrupted,
    Fault::BadRenewal,
    Fault::Sibling,
    Fault::Renew,
    Fault::Revoke,
];

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
pub enum Probe {
    Answers(String),
    Refusal(String, String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub fault: Fault,
    pub before: Probe,
    pub during: Probe,
    pub after: Probe,
    pub stale: Probe,
    pub restored: Probe,
    pub changed_sha256: String,
    pub status: String,
    pub withdrawn_ns: u64,
    pub renewal_ns: u64,
    pub checked_bytes: u64,
    pub restart_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub dense: bool,
    pub root_sha256: String,
    pub copies: usize,
    pub cloned: usize,
    pub prepare_ns: u64,
    pub opens: Vec<Open>,
    pub incidents: Vec<Incident>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub columns_sha256: String,
    pub device: Device,
    pub limits: Limits,
    pub histories: Vec<History>,
}
