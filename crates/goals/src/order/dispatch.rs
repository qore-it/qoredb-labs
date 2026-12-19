//! D065 live quorum and isolated, non-authoritative dispatch evidence.
use super::wave;
use serde::{Deserialize, Serialize};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/dispatch-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/dispatch-protocol.md");
pub const SCHEMA: &str = "qoredb-reference/dispatch-order/v1";
pub const REPEATS: u8 = 6;
pub const STACK: usize = 2 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Scoped,
    Resident,
    Owner,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub repeat: u8,
    pub shape: wave::Shape,
    pub pending: bool,
    pub arm: Arm,
}

impl Case {
    pub fn wave(self) -> wave::Case {
        wave::Case {
            repeat: self.repeat,
            shape: self.shape,
            path: wave::Path::InlineSeal,
        }
    }
}

pub fn schedule() -> Vec<Case> {
    let mut agenda = vec![];
    let mut groups = [
        (wave::Shape::Guarded, false),
        (wave::Shape::Reply, false),
        (wave::Shape::Reply, true),
    ];
    for repeat in 0..REPEATS {
        for (shape, pending) in groups {
            let mut arms = [Arm::Scoped, Arm::Resident];
            if repeat % 2 == 1 {
                arms.reverse();
            }
            for arm in arms {
                agenda.push(Case {
                    repeat,
                    shape,
                    pending,
                    arm,
                });
            }
        }
        groups.rotate_left(1);
    }
    agenda
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub begin: u64,
    pub end: u64,
    pub count: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub span: Span,
    pub jobs: Vec<[u64; 2]>,
    pub frames_sha256: String,
    pub cpu_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub history: wave::Sample,
    pub records: [String; 3],
    pub launch_ns: u64,
    pub ready_ns: u64,
    pub elected_ns: u64,
    pub cpu_ns: u64,
    pub stopped_ns: u64,
    pub rounds: Vec<Span>,
    pub replay_begin_ns: u64,
    pub replay_ready_ns: u64,
    pub replay_end_ns: u64,
    pub probes: Vec<Probe>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub plan_sha256: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub domain: [u8; 16],
    pub genesis_sha256: String,
    pub samples: Vec<Sample>,
}
