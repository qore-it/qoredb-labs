//! Wire evidence for generated ordering comparisons. No engine dependency.
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub mod address;
pub mod causal;
pub mod delivery;
pub mod dispatch;
pub mod file;
pub mod layout;
pub mod lifecycle;
pub mod mount;
pub mod native;
pub mod online;
pub mod owner;
pub mod sector;
pub mod value;
pub mod wave;

pub const SCHEMA: &str = "qoredb-reference/late-order/v1";
pub const VOTE_SCHEMA: &str = "qoredb-reference/vote-order/v1";
pub const INCREMENTAL_SCHEMA: &str = "qoredb-reference/incremental-order/v1";
pub const CUT_SCHEMA: &str = "qoredb-reference/cut-order/v1";
pub const PROFILE: &str = "generated-local";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Study {
    Late,
    Vote,
    Incremental,
    Cut,
}

impl Study {
    pub fn plan(self) -> (&'static str, Vec<Case>, usize) {
        match self {
            Self::Cut => (
                CUT_SCHEMA,
                rotated(
                    [
                        Arm::Inline,
                        Arm::InlineSeal,
                        Arm::Reference,
                        Arm::ReferenceSeal,
                        Arm::Delta,
                    ],
                    10,
                    &[
                        (32, false, false),
                        (472, false, false),
                        (472, true, false),
                        (472, false, true),
                        (472, true, true),
                    ],
                ),
                10,
            ),
            Self::Late => (SCHEMA, schedule(), 10),
            Self::Vote => (VOTE_SCHEMA, vote_schedule(), 12),
            Self::Incremental => (
                INCREMENTAL_SCHEMA,
                rotated(
                    [
                        Arm::DirectDraft,
                        Arm::BallotDraft,
                        Arm::Full,
                        Arm::Probe,
                        Arm::Delta,
                    ],
                    10,
                    &[
                        (472, false, false),
                        (472, true, false),
                        (472, false, true),
                        (472, true, true),
                    ],
                ),
                10,
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Arm {
    Direct,
    Carry,
    Log,
    Late,
    LateCarry,
    Ballot,
    DirectDraft,
    BallotDraft,
    Full,
    Probe,
    Delta,
    Inline,
    InlineSeal,
    Reference,
    ReferenceSeal,
}

impl Arm {
    pub fn staged(self) -> bool {
        matches!(self, Self::Late | Self::LateCarry)
    }

    pub fn carry(self) -> bool {
        self.recheck()
            || matches!(
                self,
                Self::Carry
                    | Self::LateCarry
                    | Self::Ballot
                    | Self::DirectDraft
                    | Self::BallotDraft
            )
    }

    pub fn ballot(self) -> bool {
        self.recheck() || matches!(self, Self::Ballot | Self::BallotDraft)
    }

    pub fn draft(self) -> bool {
        self.recheck() || matches!(self, Self::DirectDraft | Self::BallotDraft)
    }

    pub fn precheck(self) -> bool {
        self.linked() || matches!(self, Self::Probe | Self::Delta)
    }

    pub fn linked(self) -> bool {
        matches!(
            self,
            Self::Inline | Self::InlineSeal | Self::Reference | Self::ReferenceSeal
        )
    }

    pub fn reference(self) -> bool {
        matches!(self, Self::Reference | Self::ReferenceSeal)
    }

    pub fn sealed(self) -> bool {
        matches!(self, Self::InlineSeal | Self::ReferenceSeal)
    }

    pub fn recheck(self) -> bool {
        self == Self::Full || self.precheck()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub arm: Arm,
    pub repeat: u8,
    pub bytes: usize,
    pub race: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wide: bool,
}

const ORIGINAL: &[(usize, bool, bool)] =
    &[(32, false, false), (472, false, false), (472, true, false)];

pub fn schedule() -> Vec<Case> {
    rotated(
        [Arm::Direct, Arm::Carry, Arm::Log, Arm::Late, Arm::LateCarry],
        10,
        ORIGINAL,
    )
}

pub fn vote_schedule() -> Vec<Case> {
    rotated(
        [Arm::Carry, Arm::Ballot, Arm::DirectDraft, Arm::BallotDraft],
        12,
        ORIGINAL,
    )
}

fn rotated<const N: usize>(
    mut arms: [Arm; N],
    repetitions: u8,
    workloads: &[(usize, bool, bool)],
) -> Vec<Case> {
    let mut cases = Vec::new();
    for repeat in 0..repetitions {
        if repeat == repetitions / 2 {
            arms.reverse();
        }
        for &(bytes, race, wide) in workloads {
            cases.extend(arms.map(|arm| Case {
                arm,
                repeat,
                bytes,
                race,
                wide,
            }));
        }
        arms.rotate_left(1);
    }
    cases
}

pub fn payload(i: u8, key: u8, len: usize) -> String {
    let mut state = (u64::from(i) << 8) + u64::from(key) + 1;
    (0..len)
        .map(|j| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            if j % 16 == 15 {
                ' '
            } else {
                char::from(b'a' + ((state >> 32) % 26) as u8)
            }
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub domain: [u8; 16],
    pub genesis_sha256: String,
    pub samples: Vec<Sample>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub wire_sha256: String,
    pub start_ns: u64,
    pub deposited_ns: u64,
    pub ordering_ns: u64,
    pub selecting_ns: u64,
    pub ack_ns: u64,
    pub drained_ns: u64,
    pub reopen_ns: u64,
    pub voters: [Meter; 2],
    pub outcomes: Value,
    pub retried: Value,
    pub head: String,
    pub reopened_head: String,
    pub cuts: Vec<String>,
    pub recovered_cuts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lagging_pages: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meter {
    pub member: u8,
    pub ledger_start: u64,
    pub ledger_ack: u64,
    pub ledger_end: u64,
    pub ledger_bytes: u64,
    pub ledger_growth: u64,
    pub projection_growth: u64,
    pub ack_debt: u64,
    pub end_debt: u64,
    pub carried: u64,
    pub installed: u64,
    pub writes: u64,
    pub written_bytes: u64,
    pub reads: u64,
    pub read_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_growth: Option<[u64; 3]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    pub start_ns: u64,
    pub finish_ns: u64,
    pub request: String,
    pub response: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vote: Option<VoteTimes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probing: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Value>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoteTimes {
    pub validation: [u64; 2],
    pub prepared: u64,
    pub ledger: [u64; 2],
    pub draft: Option<[u64; 2]>,
}
