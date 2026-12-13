//! Single-candidate experiment. Only an activated cut can serve.

mod authority;
mod pack;
mod query;
mod session;
#[cfg(test)]
mod tests;

pub use authority::{Completion, Interval, Round};
pub use pack::{Footprint, Prepared};
pub use query::Fork;
pub use session::{Batch, Publication, Takeover};

use crate::{
    CommitRequest, Mutation, Operation, RecoveryMode, Selector, Store, StoreId, StoreOptions,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Instant;

const CAP: u8 = 8;
const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};
type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    Invalid,
    Stale,
    Conflict,
    Mismatch,
    Denied,
    Coverage,
    Corrupt,
    Unavailable,
    Limit,
    Unknown,
    Busy,
}

impl From<crate::Error> for Failure {
    fn from(e: crate::Error) -> Self {
        match e {
            crate::Error::RequestConflict => Self::Mismatch,
            crate::Error::Corrupt(_) => Self::Corrupt,
            crate::Error::OutcomeUnknown(_) => Self::Unknown,
            _ => Self::Unavailable,
        }
    }
}
impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Unavailable
    }
}

fn encode<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| Failure::Invalid)
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Failure::Corrupt)
}
pub fn hash(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in Sha256::digest(bytes).as_slice() {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 15)] as char);
    }
    out
}
fn tag<T: Serialize>(v: &T) -> Result<String> {
    Ok(hash(&encode(v)?))
}
fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap_or(u64::MAX)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Authority {
    Ordered,
    Grants,
    Zones,
    Selector,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Full,
    Tail,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub key: u8,
    pub time: i64,
    pub value: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub start: u8,
    pub end: u8,
    pub checked_to: u8,
}

/// All requests observe the same empty, enrolled parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub domain: String,
    pub id: u32,
    pub gap: Option<Gap>,
    pub puts: Vec<Put>,
    pub erase: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Commit,
    Conflict,
    ReadOnly,
    Policy,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub slot: u8,
    pub id: u32,
    pub verdict: Verdict,
    pub events: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub domain: String,
    pub through: u8,
    pub commitment: String,
    pub policy: u8,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub slot: u8,
    pub ordinal: u8,
    pub key: u8,
    pub time: i64,
    pub text: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub slot: u8,
    pub id: u32,
    pub changes: Vec<Document>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Span {
    offset: u64,
    len: u64,
    digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Row {
    receipt: Receipt,
    body: Span,
    commitment: String,
    erase: Option<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    slot: u8,
    ordinal: u8,
    time: i64,
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Index {
    rows: Vec<Row>,
    keys: BTreeMap<u8, Vec<Version>>,
    terms: BTreeMap<String, Vec<(u8, u8, u8, u16)>>,
    ids: BTreeMap<u32, u8>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Reads {
    pub indexes: u32,
    pub index_bytes: u64,
    pub replayed: u8,
    pub replay_bytes: u64,
    pub bodies: u64,
    pub body_bytes: u64,
}

pub struct Reader {
    _lease: std::sync::Arc<File>,
    domain: String,
    through: u8,
    policy: u8,
    erased: Option<u8>,
    files: Vec<File>,
    indexes: Vec<Index>,
    reads: Reads,
}

impl Reader {
    pub fn through(&self) -> u8 {
        self.through
    }
    pub fn reads(&self) -> Reads {
        self.reads
    }
    pub fn domain(&self) -> &str {
        &self.domain
    }
    fn row(&self, n: u8) -> Result<&Row> {
        if n == 0 || n > self.through {
            return Err(Failure::Stale);
        }
        let pos = (n - 1) as usize;
        self.indexes
            .get(pos / CAP as usize)
            .and_then(|i| i.rows.get(pos % CAP as usize))
            .filter(|r| r.receipt.slot == n)
            .ok_or(Failure::Coverage)
    }
}
