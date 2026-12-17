//! Wire evidence for the generated late-order comparison. No engine dependency.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: &str = "qoredb-reference/late-order/v1";
pub const VOTE_SCHEMA: &str = "qoredb-reference/vote-order/v1";
pub const PROFILE: &str = "generated-local";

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
}

impl Arm {
    pub fn staged(self) -> bool {
        matches!(self, Self::Late | Self::LateCarry)
    }

    pub fn carry(self) -> bool {
        matches!(
            self,
            Self::Carry | Self::LateCarry | Self::Ballot | Self::DirectDraft | Self::BallotDraft
        )
    }

    pub fn ballot(self) -> bool {
        matches!(self, Self::Ballot | Self::BallotDraft)
    }

    pub fn draft(self) -> bool {
        matches!(self, Self::DirectDraft | Self::BallotDraft)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub arm: Arm,
    pub repeat: u8,
    pub bytes: usize,
    pub race: bool,
}

pub fn schedule() -> Vec<Case> {
    rotated(
        [Arm::Direct, Arm::Carry, Arm::Log, Arm::Late, Arm::LateCarry],
        10,
    )
}

pub fn vote_schedule() -> Vec<Case> {
    rotated(
        [Arm::Carry, Arm::Ballot, Arm::DirectDraft, Arm::BallotDraft],
        12,
    )
}

fn rotated<const N: usize>(mut arms: [Arm; N], repetitions: u8) -> Vec<Case> {
    let mut cases = Vec::new();
    for repeat in 0..repetitions {
        if repeat == repetitions / 2 {
            arms.reverse();
        }
        for (bytes, race) in [(32, false), (472, false), (472, true)] {
            cases.extend(arms.map(|arm| Case {
                arm,
                repeat,
                bytes,
                race,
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
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoteTimes {
    pub validation: [u64; 2],
    pub prepared: u64,
    pub ledger: [u64; 2],
    pub draft: Option<[u64; 2]>,
}
