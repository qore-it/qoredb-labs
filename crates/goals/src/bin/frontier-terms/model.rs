//! Exact parse of the generated Span log: versions, cuts, forks and policy changes.

use std::error::Error;

pub type Failure = Box<dyn Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Failure>;

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into().into())
}

pub const FIRST_POSITION: u64 = 25;
pub const LAST_POSITION: u64 = 408;
pub const EXPECTED_TRANSACTIONS: usize = 384;
pub const EXPECTED_VERSIONS: usize = 1536;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VersionId {
    pub branch: u16,
    pub position: u64,
    pub ordinal: u16,
}

impl VersionId {
    pub fn key(&self) -> String {
        format!("{}.{}.{}", self.branch, self.position, self.ordinal)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Put(String),
    Restore(String),
    Delete,
}

impl Edit {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Put(text) | Self::Restore(text) => Some(text),
            Self::Delete => None,
        }
    }

    pub fn live(&self) -> bool {
        !matches!(self, Self::Delete)
    }
}

#[derive(Clone, Debug)]
pub struct Version {
    pub id: VersionId,
    pub key: u32,
    pub time: i64,
    pub edit: Edit,
    pub policy: u64,
    pub actor: u32,
    pub domain: [u8; 16],
}

impl Version {
    pub fn text(&self) -> Option<&str> {
        self.edit.text()
    }

    pub fn live(&self) -> bool {
        self.edit.live()
    }
}

#[derive(Clone, Debug)]
pub struct Cut {
    pub epoch: u64,
    pub group: u64,
    pub through: u64,
    pub checkpoint: u64,
    pub commitment: String,
}

#[derive(Clone, Debug)]
pub struct Transaction {
    pub position: u64,
    pub branch: u16,
    pub actor: u32,
    pub cut: Cut,
    pub versions: Vec<Version>,
}

#[derive(Clone, Debug)]
pub enum PolicyChange {
    Deny(u32, bool),
    Block(u32, bool),
    Erase(u32),
}

#[derive(Clone, Debug)]
pub struct PolicyRecord {
    pub position: u64,
    pub id: u64,
    pub change: PolicyChange,
}

#[derive(Clone, Debug)]
pub struct Fork {
    pub position: u64,
    pub child: u16,
    pub owner: u32,
    pub base_branch: u16,
    pub base_through: u64,
}

#[derive(Clone, Debug)]
pub struct History {
    pub domain: [u8; 16],
    pub transactions: Vec<Transaction>,
    pub forks: Vec<Fork>,
    pub policies: Vec<PolicyRecord>,
    pub policy_tip: u64,
    pub max_position: u64,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub start: usize,
    pub end: usize,
    pub norm: String,
}

pub fn words(text: &str) -> Vec<Word> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if start < index {
            let raw = &text[start..index];
            out.push(Word {
                start,
                end: index,
                norm: raw.to_ascii_lowercase(),
            });
        }
    }
    out
}

pub fn token_count(text: &str) -> usize {
    text.split_ascii_whitespace().count()
}
