//! Evidence for bounded preparation and release over a continuing history.
use super::*;

pub const SCHEMA: &str = "qoredb-reference/wave-order/v1";
pub const REPETITIONS: u8 = 10;
pub const WIDTH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Open,
    Guarded,
    Reply,
    Abandon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Path {
    InlineSeal,
    Single,
    Ahead,
    SingleDrain,
    AheadDrain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub repeat: u8,
    pub path: Path,
    pub shape: Shape,
}

impl Case {
    pub fn releases(self) -> usize {
        if self.shape == Shape::Abandon { 1 } else { 3 }
    }
    pub fn advance(self) -> bool {
        matches!(self.path, Path::Ahead | Path::AheadDrain) && self.shape != Shape::Reply
    }
    pub fn batch_retirement(self) -> bool {
        matches!(self.path, Path::SingleDrain | Path::AheadDrain)
    }
    pub fn builds(self) -> usize {
        if self.path == Path::InlineSeal {
            0
        } else if self.advance() {
            3
        } else {
            self.releases()
        }
    }
}

pub const SHAPES: [Shape; 4] = [Shape::Open, Shape::Guarded, Shape::Reply, Shape::Abandon];
pub const PATHS: [Path; 5] = [
    Path::InlineSeal,
    Path::Single,
    Path::Ahead,
    Path::SingleDrain,
    Path::AheadDrain,
];

pub fn schedule() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut paths = PATHS;
    for repeat in 0..REPETITIONS {
        if repeat == REPETITIONS / 2 {
            paths.reverse();
        }
        for shape in SHAPES {
            cases.extend(paths.map(|path| Case {
                repeat,
                path,
                shape,
            }));
        }
        paths.rotate_left(1);
    }
    cases
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub profile: String,
    pub domain: [u8; 16],
    pub binary_sha256: String,
    pub genesis_sha256: String,
    pub samples: Vec<Sample>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub case: Case,
    pub wire_sha256: String,
    pub start_ns: u64,
    pub steps: Vec<Step>,
    pub abandoned_ns: u64,
    pub drained_ns: u64,
    pub reopen_ns: u64,
    pub totals: [Totals; 2],
    pub copies: Vec<Copy>,
    pub cuts: Vec<String>,
    pub recovered: Vec<String>,
    pub views_sha256: String,
    pub reopened_views_sha256: String,
    pub live_retries_sha256: String,
    pub retry: Value,
    pub reopened_head: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub inputs_ns: u64,
    pub launched_ns: u64,
    pub release_ns: u64,
    pub ack_ns: u64,
    pub read_ns: u64,
    pub flushed_ns: u64,
    pub end_ns: u64,
    pub tip: String,
    pub decisions: Value,
    pub delivered: String,
    pub members: [Mark; 2],
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub member: u8,
    pub ledger_sequence: u64,
    pub vote_bytes: u64,
    pub installed: u64,
    pub pending: u64,
    pub proof_through: u64,
    pub carried: u64,
    pub folds: u64,
    pub seals: u64,
    pub open_handles: usize,
    pub retired: u64,
    pub retire_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub member: u8,
    pub ledger_end: u64,
    pub ledger_bytes: u64,
    pub ledger_growth: u64,
    pub projection_growth: u64,
    pub catalog_commits: u64,
    pub owner_commits: u64,
    pub installed: u64,
    pub proof_through: u64,
    pub folds: u64,
    pub seals: u64,
    pub active_files: Vec<File>,
    pub retired: u64,
    pub retire_ns: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub dir: String,
    pub bytes: u64,
    pub blocks: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copy {
    pub member: u8,
    pub catalog: String,
    pub pin: Value,
    pub fork: [u64; 2],
    pub build: [u64; 2],
    pub install: [u64; 2],
    pub verify: [u64; 2],
    pub ready: u64,
    pub file_bytes: u64,
    pub installed_file_bytes: u64,
    pub reflink: bool,
    pub validated: u64,
    pub staged_positions: u64,
    pub owner_commits: u64,
    pub catalog_commits: u64,
    pub peak_bytes: u64,
    pub abandoned: bool,
}
