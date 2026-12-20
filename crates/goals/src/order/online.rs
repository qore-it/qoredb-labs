//! D068 causal record construction and selection, distinct from the D067 transport.
use super::{delivery, dispatch, wave::Shape};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/online-order/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Path {
    View,
    Index,
    Fields,
}

pub fn schedule() -> Vec<(Path, dispatch::Case)> {
    let mut groups = [
        (Shape::Guarded, false),
        (Shape::Reply, false),
        (Shape::Reply, true),
    ];
    let mut out = vec![];
    for repeat in 0..6 {
        let mut paths = [Path::View, Path::Index];
        if repeat % 2 == 1 {
            paths.reverse();
        }
        for (shape, pending) in groups {
            out.extend(paths.map(|arm| {
                (
                    arm,
                    dispatch::Case {
                        shape,
                        pending,
                        repeat,
                        arm: dispatch::Arm::Resident,
                    },
                )
            }));
        }
        groups.rotate_left(1);
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub member: u8,
    pub offered_at: u64,
    pub accepted_through: u64,
    pub applied_through: u64,
    pub body_bytes: u64,
    pub body_sha256: String,
    pub page_sha256: String,
    pub record_sha256: String,
    pub stage_ns: u64,
    pub bind_ns: u64,
    pub activate_ns: u64,
    pub points: u64,
    pub follows: u64,
    pub point_bytes: u64,
    pub follow_bytes: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub path: Path,
    pub delivery: delivery::Sample,
    pub voters: [[Stamp; 3]; 2],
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
