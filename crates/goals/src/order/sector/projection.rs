use super::{Counters, Device, Probe, Shape};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/fold-routes/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    pub probe: Probe,
    pub width: usize,
    pub requests: usize,
    pub hits: usize,
    pub answers_sha256: String,
    pub routes: u64,
    pub data: [u64; 5],
    pub before: Counters,
    pub after: Counters,
    pub read_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub shape: Shape,
    pub k: usize,
    pub root_sha256: String,
    pub missing: u8,
    pub alignment: [u32; 3],
    pub elapsed_ns: u64,
    pub folded: bool,
    pub description: Vec<u8>,
    pub passes: Vec<Pass>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub profile: String,
    pub binary_sha256: String,
    pub sector_sha256: String,
    pub device: Device,
    pub indexes: Vec<Index>,
}
