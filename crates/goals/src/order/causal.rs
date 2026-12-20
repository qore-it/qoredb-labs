//! D072 evidence. A manifest pins each complete history separately.
use super::{layout, lifecycle, online, wave};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: &str = "qoredb-reference/causal-order/v1";
pub const REPEATS: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    View,
    Index,
    LateScan,
    EarlyScan,
    LateFixed,
    EarlyFixed,
    LateAdaptive,
    EarlyAdaptive,
}

pub const ARMS: [Arm; 8] = [
    Arm::View,
    Arm::Index,
    Arm::LateScan,
    Arm::EarlyScan,
    Arm::LateFixed,
    Arm::EarlyFixed,
    Arm::LateAdaptive,
    Arm::EarlyAdaptive,
];

impl Arm {
    pub fn policy(self) -> Option<u8> {
        match self {
            Self::View | Self::Index => None,
            Self::LateScan | Self::EarlyScan => Some(0),
            Self::LateFixed | Self::EarlyFixed => Some(16),
            Self::LateAdaptive | Self::EarlyAdaptive => Some(255),
        }
    }

    pub fn early(self) -> bool {
        matches!(
            self,
            Self::EarlyScan | Self::EarlyFixed | Self::EarlyAdaptive
        )
    }
}

pub fn schedule() -> Vec<(Arm, layout::Case)> {
    let mut arms = ARMS;
    let mut callers = [
        (wave::Shape::Guarded, false),
        (wave::Shape::Reply, false),
        (wave::Shape::Reply, true),
    ];
    let mut result = vec![];
    for repeat in 0..REPEATS {
        for (shape, pending) in callers {
            for arm in arms {
                let path = if arm == Arm::View {
                    online::Path::View
                } else {
                    online::Path::Index
                };
                result.push((
                    arm,
                    layout::Case {
                        arm: layout::Arm::Base,
                        shape,
                        pending,
                        repeat,
                        path,
                    },
                ));
            }
        }
        arms.rotate_left(3);
        callers.rotate_left(1);
    }
    result
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub member: u8,
    pub through: u64,
    pub early: bool,
    pub policy: u8,
    pub transcript_bytes: u64,
    pub reparsed_bytes: u64,
    pub feature_bytes: u64,
    pub feature_tokens: u64,
    pub discarded_bytes: u64,
    pub discarded_tokens: u64,
    pub packed_bytes: u64,
    pub frame_bytes: u64,
    pub frame_sha256: String,
    pub feature_ns: u64,
    pub encode_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub arm: Arm,
    pub builds: Option<[[Build; 3]; 2]>,
    pub current_hits: Value,
    pub queries: [u64; 2],
    pub current_ns: [u64; 2],
    pub starts_ns: [u64; 2],
    pub rank_trace: Vec<super::Exchange>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub history: lifecycle::Sample,
    pub extra: Extra,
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
    pub samples: Vec<String>,
}

#[test]
fn late_and_early_occupy_every_order_position() {
    let list = schedule();
    assert_eq!(list.len(), 192);
    for arm in ARMS {
        for (shape, pending) in [
            (wave::Shape::Reply, true),
            (wave::Shape::Reply, false),
            (wave::Shape::Guarded, false),
        ] {
            let mut positions = [0; 8];
            for (i, (a, c)) in list.iter().enumerate() {
                if *a == arm && c.shape == shape && c.pending == pending {
                    positions[i % 8] += 1;
                    assert_eq!(c.path == online::Path::View, arm == Arm::View);
                }
            }
            assert_eq!(positions, [1; 8]);
        }
    }
}
