//! Evidence for accessing an existing cut; never an election.
use super::{wave::Shape, *};

pub const SCHEMA: &str = "qoredb-reference/mount-order/v1";
pub const EPOCH: u64 = 7;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub file_sha256: String,
    pub domain: [u8; 16],
    pub layouts: Vec<Layout>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub shape: Shape,
    pub k: usize,
    pub epoch: u64,
    pub root_sha256: String,
    pub packs: Vec<String>,
    pub build_ns: u64,
    pub install_ns: u64,
    pub cases: Vec<Case>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub live: u8,
    pub owner_ns: u64,
    pub owner_bytes: u64,
    pub readers: Vec<Readback>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readback {
    pub root_role: usize,
    pub mount_ns: u64,
    pub query_ns: u64,
    pub audit_ns: u64,
    pub cuts_sha256: String,
    pub point_sha256: String,
    pub retry_sha256: String,
    pub feed: Work,
    pub point: Work,
    pub retry: Work,
    pub audit: Work,
}

#[derive(Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub pages: u64,
    pub decoded: u64,
    pub physical: u64,
    pub roles: [u64; 6],
}
