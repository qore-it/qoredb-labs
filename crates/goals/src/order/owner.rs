//! D066 measured dispatch on checked histories, separate from live decisions.
use super::{dispatch, wave::Shape};
use serde::{Deserialize, Serialize};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/owner-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/owner-protocol.md");
pub const SCHEMA: &str = "qoredb-reference/owner-order/v1";
pub const WAIT_MS: u64 = 5000;
pub const DESCRIPTOR: u64 = 4096;
pub const TAG: u64 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Path {
    Resident,
    Polled,
    Serial,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub source: usize,
    pub arm: Path,
}

pub fn schedule() -> Vec<Case> {
    let mut out = vec![];
    for (source, c) in dispatch::schedule().into_iter().enumerate() {
        if c.arm != dispatch::Arm::Resident {
            continue;
        }
        let mut paths = [Path::Resident, Path::Polled, Path::Serial, Path::Ready];
        if c.repeat % 3 == 1 {
            paths.rotate_left(2);
        }
        if c.repeat % 2 == 1 {
            paths.reverse();
        }
        out.extend(paths.map(|arm| Case { source, arm }));
    }
    out
}

pub fn live() -> [dispatch::Case; 3] {
    [
        (Shape::Guarded, false),
        (Shape::Reply, false),
        (Shape::Reply, true),
    ]
    .map(|(shape, pending)| dispatch::Case {
        repeat: 0,
        shape,
        pending,
        arm: dispatch::Arm::Owner,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub register_ns: u64,
    pub copy_ns: u64,
    pub caller_cpu_ns: u64,
    pub probe: dispatch::Probe,
}

#[derive(Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credits {
    pub issued: u64,
    pub completed: u64,
    pub empty_polls: u64,
    pub cancelled: u64,
    pub discarded: u64,
    pub outstanding: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub decode_ns: u64,
    pub ready_ns: u64,
    pub finish_ns: u64,
    pub joined_ns: u64,
    pub process_ns: u64,
    pub credits: Option<Credits>,
    pub rounds: Vec<Round>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub plan_sha256: String,
    pub binary_sha256: String,
    pub dispatch_sha256: String,
    pub qualification: String,
    pub descriptor_bytes: u64,
    pub samples: Vec<Sample>,
    pub live_domain: [u8; 16],
    pub live_genesis_sha256: String,
    pub live: Vec<dispatch::Sample>,
}
