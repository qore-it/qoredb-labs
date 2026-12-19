use super::{Counters, Device};
use crate::order::value::Source;
use serde::{Deserialize, Serialize};

pub mod admit;
pub mod columns;
pub mod custody;
pub mod fence;
pub mod overlap;
pub mod pair;
pub mod readback;
pub mod retire;

pub const SCHEMA: &str = "qoredb-reference/directory-order/v1";
pub const EPOCH: u64 = 10;
pub const GROUP: usize = 8;
pub const SLOTS: usize = 1536;

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq, Copy, Clone)]
pub enum Work {
    Latest,
    Effective,
    Migration,
}
pub const WORK: [Work; 3] = [Work::Latest, Work::Effective, Work::Migration];

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub requests: u64,
    pub hits: u64,
    pub earlier: u64,
    pub linked: u64,
    pub visits: u64,
    pub keys: u64,
    pub data: [u64; 5],
}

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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub patches: bool,
    pub missing: u8,
    pub elapsed_ns: u64,
    pub alignment: [u32; 3],
    pub directory: Vec<u8>,
    pub sweeps: Vec<Sweep>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub dense: bool,
    pub source: Source,
    pub root_sha256: String,
    pub build_ns: u64,
    pub install_ns: u64,
    pub opens: Vec<Open>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub profile: String,
    pub binary_sha256: String,
    pub routes_sha256: String,
    pub device: Device,
    pub histories: Vec<History>,
}
