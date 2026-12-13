use serde::{Deserialize, Serialize};

use super::{Fault, Pin};
use crate::VersionId;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Plan {
    Delta,
    Roots,
    Adaptive,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    Put(String),
    Delete(String),
    Restore(String),
    Denied,
    Erased,
}

impl Edit {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Put(text) | Self::Restore(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Write {
    pub key: u8,
    pub time: i64,
    pub edit: Edit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub key: u8,
    pub id: VersionId,
    pub previous: Option<VersionId>,
    pub time: i64,
    pub edit: Edit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub branch: u32,
    pub cut: Pin,
    pub policy: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Rule {
    Block(u32, bool),
    Deny(u8, bool),
    Erase(u8),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Fork {
        child: u32,
        owner: u32,
    },
    Update(Vec<Write>),
    Policy(Rule),
    #[cfg(feature = "quorum")]
    Checked(Box<super::tx::Certified>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub base: View,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Select {
    Latest,
    Oldest,
    Exact(VersionId),
    All,
    Effective(i64),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Query {
    pub select: Select,
    pub start: u8,
    pub end: u8,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub doc: Document,
    pub score: Option<Score>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub branch: u32,
    pub position: u64,
    pub request: u64,
    pub changes: Vec<Document>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    pub(super) binding: String,
    pub(super) offset: u64,
    pub(super) key: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub view: View,
    pub key: u8,
    pub select: Select,
    pub document: Option<Document>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    pub view: View,
    pub query: Option<Query>,
    pub items: Vec<T>,
    pub next: Option<Cursor>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Error {
    Storage(Fault),
    Gap,
    Forbidden,
    Erased,
    Stale,
    Invalid,
    Conflict,
    Mismatch,
    Limit,
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        Self::Storage(f)
    }
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
pub struct IndexWork {
    pub probes: u64,
    pub blocks: u64,
    pub rows: u64,
    pub postings: u64,
    pub candidates: u64,
    pub base_writes: u64,
    pub delta_writes: u64,
    pub block_bytes: u64,
    pub fetched_groups: u64,
    pub rebuild_groups: u64,
}
