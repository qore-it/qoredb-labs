//! Bounded experiment on retained, closed input, not a fresh election.
use super::wave::Shape;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: &str = "qoredb-reference/native-order/v1";
pub const MODES: [u8; 5] = [0, 8, 12, 16, 255];
pub const SHAPES: [Shape; 2] = [Shape::Guarded, Shape::Reply];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub shape: Shape,
    pub policy: u8,
    pub member: u8,
    pub file_sha256: String,
    pub frames: [u64; 3],
    pub widths: [[u8; 8]; 3],
    pub seal: u64,
    pub prepare_ns: u64,
    pub open_ns: u64,
    pub lookup_ns: u64,
    pub rank_ns: [u64; 4],
    pub cuts: Vec<String>,
    pub point_sha256: String,
    pub retry_sha256: String,
    pub probes: Value,
    pub recovery: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub qualification: String,
    pub plan_sha256: String,
    pub source_sha256: String,
    pub binary_sha256: String,
    pub domain: [u8; 16],
    pub samples: Vec<Sample>,
}
