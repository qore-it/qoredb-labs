//! D067 physical transfers alongside the unchanged logical quorum trace.
use super::{dispatch, wave::Shape};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/delivery-order/v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Path {
    Resident,
    Push,
    FetchEarly,
    FetchLate,
}

pub const PATHS: [Path; 4] = [
    Path::Resident,
    Path::Push,
    Path::FetchEarly,
    Path::FetchLate,
];

pub fn schedule() -> Vec<(Path, dispatch::Case)> {
    let mut out = vec![];
    let mut modes = [
        (Shape::Guarded, false),
        (Shape::Reply, false),
        (Shape::Reply, true),
    ];
    for repeat in 0..4 {
        let mut paths = PATHS;
        paths.rotate_left(repeat);
        for (shape, pending) in modes {
            let case = dispatch::Case {
                shape,
                pending,
                repeat: repeat as u8,
                arm: dispatch::Arm::Resident,
            };
            out.extend(paths.map(|arm| (arm, case)));
        }
        modes.rotate_left(1);
    }
    out
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub session: u64,
    pub sequence: u64,
    pub digest: String,
    pub body_sha256: Option<String>,
    pub body_bytes: u64,
    pub copied: u8,
    pub requested: u8,
    pub retired: u8,
    pub before_ns: u64,
    pub after_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub path: Path,
    pub live: dispatch::Sample,
    pub frames: Vec<Frame>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub plan_sha256: String,
    pub binary_sha256: String,
    pub qualification: String,
    pub domain: [u8; 16],
    pub genesis_sha256: String,
    pub samples: Vec<Sample>,
}
