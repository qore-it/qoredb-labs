//! D073: the response is also the traced response. Each read has a separate clock.
use super::{layout, lifecycle, online::Path, wave::Shape};
use serde::{Deserialize, Serialize};

pub use super::causal::Report;
pub const SCHEMA: &str = "qoredb-reference/address-order/v2";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arm {
    Typed,
    View,
    Index,
    Fields,
}

pub const ARMS: [Arm; 4] = [Arm::Typed, Arm::View, Arm::Index, Arm::Fields];
pub const OBSERVER: lifecycle::Arm = lifecycle::Arm {
    frontier: false,
    passive: true,
};

pub fn schedule() -> Vec<(Arm, layout::Case)> {
    let mut callers = [
        (Shape::Guarded, false),
        (Shape::Reply, false),
        (Shape::Reply, true),
    ];
    let mut arms = ARMS;
    let mut out = Vec::with_capacity(48);
    for repeat in 0..4 {
        for (shape, pending) in callers {
            out.extend(arms.map(|arm| {
                (
                    arm,
                    layout::Case {
                        arm: if arm == Arm::Typed {
                            layout::Arm::Base
                        } else {
                            layout::Arm::Slices
                        },
                        path: match arm {
                            Arm::Typed | Arm::View => Path::View,
                            Arm::Index => Path::Index,
                            Arm::Fields => Path::Fields,
                        },
                        repeat,
                        shape,
                        pending,
                    },
                )
            }));
        }
        arms.rotate_left(1);
        callers.rotate_left(1);
    }
    out
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub start: u64,
    pub sent: u64,
    pub received: u64,
    pub selected: u64,
    pub encoded: u64,
    pub consumed: u64,
    pub finish: u64,
    pub request_sha256: String,
    pub response_sha256: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub group: u8,
    pub ordinal: u8,
    pub key: u8,
    pub time: i64,
    pub start: u16,
    pub len: u16,
    pub digest: [u8; 32],
}

pub type Table = [Vec<Field>; 3];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub arm: Arm,
    pub reads: Vec<Timing>,
    pub tables: Option<[Table; 2]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub history: lifecycle::Sample,
    pub extra: Extra,
}

#[test]
fn crossed_readers_have_balanced_positions_and_unchanged_callers() {
    let cases = schedule();
    assert_eq!(cases.len(), 48);
    for (shape, pending) in [
        (Shape::Guarded, false),
        (Shape::Reply, false),
        (Shape::Reply, true),
    ] {
        for arm in ARMS {
            let mut positions = [0; 4];
            let mut repeats = [0; 4];
            for (i, (a, c)) in cases.iter().enumerate() {
                if *a == arm && (shape, pending) == (c.shape, c.pending) {
                    positions[i % 4] += 1;
                    repeats[usize::from(c.repeat)] += 1;
                    assert_eq!(c.arm.slices(), arm != Arm::Typed);
                    assert_eq!(c.path == Path::Fields, arm == Arm::Fields);
                    assert!(!c.arm.grant());
                }
            }
            assert_eq!((positions, repeats), ([1; 4], [1; 4]));
        }
    }
}
