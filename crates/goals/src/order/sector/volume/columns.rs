//! D054 read-only comparisons on two parts of one D053 history.
use super::{Charge, Counters, Device, Work};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/column-order/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    pub work: Work,
    pub width: usize,
    pub answers_sha256: String,
    pub elapsed_ns: u64,
    pub before: Counters,
    pub after: Counters,
    pub charge: Charge,
    pub prior_probes: u64,
    pub prior_winners: u64,
    pub cross_links: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub adaptive: bool,
    pub missing: [u8; 2],
    pub alignment: [u32; 3],
    pub elapsed_ns: u64,
    pub directories: [Vec<u8>; 2],
    pub minimum: i32,
    pub leaves: [Vec<u8>; 2],
    pub sweeps: Vec<Sweep>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub dense: bool,
    pub root_sha256: String,
    pub split_ns: u64,
    pub opens: Vec<Open>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub directory_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
