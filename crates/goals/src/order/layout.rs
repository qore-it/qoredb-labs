//! Fresh authorization and canonical input delivery are independent switches.
use super::{delivery, dispatch, online, wave};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-reference/layout-order/v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arm {
    Base,
    Grant,
    Slices,
    Both,
}

pub const ARMS: [Arm; 4] = [Arm::Base, Arm::Grant, Arm::Slices, Arm::Both];
impl Arm {
    pub fn grant(self) -> bool {
        matches!(self, Self::Grant | Self::Both)
    }
    pub fn slices(self) -> bool {
        matches!(self, Self::Slices | Self::Both)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub arm: Arm,
    pub path: online::Path,
    pub repeat: u8,
    pub shape: wave::Shape,
    pub pending: bool,
}

pub fn schedule() -> Vec<Case> {
    let mut groups = [
        (wave::Shape::Guarded, false),
        (wave::Shape::Reply, false),
        (wave::Shape::Reply, true),
    ];
    let mut paths = [online::Path::View, online::Path::Index];
    let mut arms = ARMS;
    let mut out = vec![];
    for repeat in 0..4 {
        for (shape, pending) in groups {
            for path in paths {
                out.extend(arms.map(|arm| Case {
                    arm,
                    path,
                    repeat,
                    shape,
                    pending,
                }));
            }
        }
        groups.rotate_left(1);
        paths.reverse();
        arms.rotate_left(1);
    }
    out
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readback {
    pub member: u8,
    pub values: u64,
    pub payload_bytes: u64,
    pub input_bytes: u64,
    pub input_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub history: wave::Sample,
    pub records: [String; 3],
    pub rounds: Vec<dispatch::Span>,
    pub frames: Vec<delivery::Frame>,
    pub voters: [[online::Stamp; 3]; 2],
    pub readback: [Readback; 2],
    pub startup_ns: u64,
    pub cpu_ns: u64,
    pub audit_ns: u64,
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
