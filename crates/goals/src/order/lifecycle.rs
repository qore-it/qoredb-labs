//! D070: cross local projection format with synchronous or passive evidence.
use super::{layout, online, wave};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: &str = "qoredb-reference/lifecycle-order/v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub frontier: bool,
    pub passive: bool,
}

pub const ARMS: [Arm; 4] = [
    Arm {
        frontier: false,
        passive: false,
    },
    Arm {
        frontier: false,
        passive: true,
    },
    Arm {
        frontier: true,
        passive: false,
    },
    Arm {
        frontier: true,
        passive: true,
    },
];

pub fn schedule() -> Vec<(Arm, layout::Case)> {
    let mut arms = ARMS;
    let mut groups = [
        (wave::Shape::Guarded, false),
        (wave::Shape::Reply, false),
        (wave::Shape::Reply, true),
    ];
    let mut result = vec![];
    for repeat in 0..4 {
        for (shape, pending) in groups {
            let case = layout::Case {
                arm: layout::Arm::Base,
                path: online::Path::View,
                repeat,
                shape,
                pending,
            };
            result.extend(arms.map(|arm| (arm, case)));
        }
        groups.rotate_left(1);
        arms.rotate_left(1);
    }
    result
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub member: u8,
    pub term: u64,
    pub domain: [u8; 16],
    pub generation: u64,
    pub through: u64,
    pub policy: u64,
    pub digest: String,
    pub interval: [u64; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub capture: Option<[Capture; 2]>,
    pub sync_end_ns: Option<u64>,
    pub checked_ns: u64,
    pub audit: [wave::Mark; 2],
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub ledger: u64,
    pub projection: u64,
    pub blocks: u64,
    pub block_bytes: u64,
    pub postings: u64,
    pub installed: u64,
    pub proof_through: u64,
    pub catalog_commits: u64,
    pub owner_commits: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub arm: Arm,
    pub base: layout::Sample,
    pub receipts: [Observation; 3],
    pub drained: [[Reading; 2]; 3],
    pub mailbox_bytes: u64,
    pub ranking: Value,
    pub groups: [[u64; 2]; 3],
    pub search_ns: [[u64; 2]; 3],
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

#[test]
fn each_probe_has_a_balanced_control() {
    let schedule = schedule();
    assert_eq!(schedule.len(), 48);
    for (shape, pending) in [
        (wave::Shape::Guarded, false),
        (wave::Shape::Reply, false),
        (wave::Shape::Reply, true),
    ] {
        for arm in ARMS {
            let mut at = [0; 4];
            for (i, (a, c)) in schedule.iter().enumerate() {
                if *a == arm && (c.shape, c.pending) == (shape, pending) {
                    at[i % 4] += 1;
                }
            }
            assert_eq!(at, [1; 4]);
        }
    }
}
