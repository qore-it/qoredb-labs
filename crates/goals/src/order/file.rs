//! Indexed outcome record experiment. No write here grants a vote.
use super::{
    wave::{SHAPES, Shape},
    *,
};

pub const SCHEMA: &str = "qoredb-reference/file-order/v1";
pub const REPETITIONS: u8 = 16;
pub const ARMS: [(Io, Layout); 4] = [
    (Io::Buffered, Layout::Joint),
    (Io::Buffered, Layout::Split),
    (Io::Direct, Layout::Joint),
    (Io::Direct, Layout::Split),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Io {
    Buffered,
    Direct,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Joint,
    Split,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub shape: Shape,
    pub repeat: u8,
    pub io: Io,
    pub layout: Layout,
}

pub fn schedule() -> Vec<Case> {
    let mut arms = ARMS;
    let mut out = vec![];
    for repeat in 0..REPETITIONS {
        if repeat == REPETITIONS / 2 {
            arms.reverse();
        }
        for shape in SHAPES {
            out.extend(arms.map(|(io, layout)| Case {
                shape,
                repeat,
                io,
                layout,
            }));
        }
        arms.rotate_left(1);
    }
    out
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    pub member: u8,
    pub start_ns: u64,
    pub returned_ns: u64,
    pub finish_ns: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub begin_ns: u64,
    pub body: Option<[Stamp; 2]>,
    pub cut: [Stamp; 2],
    pub done_ns: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub setup_ns: u64,
    pub rounds: Vec<Round>,
    pub readback_ns: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub profile: String,
    pub qualification: String,
    pub binary_sha256: String,
    pub wave_sha256: String,
    pub domain: [u8; 16],
    pub samples: Vec<Sample>,
    pub faults: Vec<Incident>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub timing: Timing,
    pub reads: [Readback; 2],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readback {
    pub open_ns: u64,
    pub verify_ns: u64,
    pub query_ns: u64,
    pub facts: Facts,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub file_sha256: String,
    pub bytes: u64,
    pub directory_bytes: u64,
    pub verified_body_bytes: u64,
    pub cuts: Vec<String>,
    pub feed_bytes: u64,
    pub point_sha256: String,
    pub point_queries: u64,
    pub point_hits: u64,
    pub point_bytes: u64,
    pub retry_sha256: String,
    pub retry_bytes: u64,
    pub changed_refusals: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loss {
    Directory,
    Body,
    Both,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incident {
    pub shape: Shape,
    pub loss: Loss,
    pub missing: u8,
    pub pending: u8,
    pub damaged_sha256: String,
    pub positions: u64,
    pub transferred: u64,
    pub restored: bool,
    pub final_sha256: String,
}
