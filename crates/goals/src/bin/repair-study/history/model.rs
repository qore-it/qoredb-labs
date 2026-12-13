//! Ordered logical history served by the live repair-018 journal.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use super::DOMAIN;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Put {
    pub key: u16,
    pub time: i64,
    pub value: i64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdraw {
    pub keys: Vec<u16>,
    pub terms: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub id: u64,
    pub at: i64,
    pub puts: Vec<Put>,
    pub empty: Option<(u16, u16)>,
    pub withdraw: Option<Withdraw>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Committed,
    ReadOnly,
    Conflict,
    Withdrawn,
    Policy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub position: u32,
    pub id: u64,
    pub verdict: Verdict,
    pub events: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionRecord {
    pub position: u32,
    pub id: u64,
    pub at: i64,
    pub verdict: Verdict,
    pub puts: Vec<Put>,
    pub empty: Option<(u16, u16)>,
    pub withdraw: Option<Withdraw>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub position: u32,
    pub time: i64,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrence {
    pub position: u32,
    pub key: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedTxn {
    pub position: u32,
    pub id: u64,
    pub verdict: Verdict,
    pub events: Vec<FeedEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedEvent {
    Value { key: u16, time: i64, value: i64 },
    Policy { keys: Vec<u16>, terms: Vec<String> },
    Erased { key: u16 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub epoch: u32,
    pub at: u32,
    pub withdrawn_keys: BTreeSet<u16>,
    pub withdrawn_terms: BTreeSet<String>,
}

impl Policy {
    pub fn as_of(records: &[PositionRecord], cut: u32) -> Self {
        let mut policy = Self::default();
        for row in records.iter().filter(|r| r.position <= cut) {
            if row.verdict == Verdict::Policy {
                policy.epoch += 1;
                policy.at = row.position;
                if let Some(w) = &row.withdraw {
                    policy.withdrawn_keys.extend(w.keys.iter().copied());
                    policy.withdrawn_terms.extend(w.terms.iter().cloned());
                }
            }
        }
        policy
    }

    pub fn refuses_key(&self, key: u16) -> bool {
        self.withdrawn_keys.contains(&key)
    }

    pub fn refuses_term(&self, term: &str) -> bool {
        self.withdrawn_terms.contains(term)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub through: u32,
    pub attempts: u32,
    pub positions: Vec<PositionRecord>,
    pub receipts: BTreeMap<u64, StoredReceipt>,
    pub versions: BTreeMap<u16, Vec<Version>>,
    pub postings: BTreeMap<String, Vec<Occurrence>>,
    pub feed: Vec<FeedTxn>,
    pub policy: Policy,
    pub feed_cursor: u32,
    pub feed_digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredReceipt {
    pub intent: Intent,
    pub receipt: Receipt,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct PointHit {
    pub position: u32,
    pub time: i64,
    pub value: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Point {
    Value(PointHit),
    Absent,
    Withdrawn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RangeRow {
    pub key: u16,
    pub position: u32,
    pub time: i64,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ranked {
    pub key: u16,
    pub matched: u32,
    pub occurrences: u32,
    pub latest: u32,
}

pub const FEED_ROOT: &str = "qoredb-repair018/feed-root";

pub fn feed_root() -> String {
    sha256_hex(FEED_ROOT.as_bytes())
}

#[derive(Serialize)]
struct CommitView<'a> {
    schema: &'static str,
    domain: u32,
    through: u32,
    positions: &'a [PositionRecord],
    policy: &'a Policy,
}

pub fn commitment_of(through: u32, positions: &[PositionRecord], policy: &Policy) -> String {
    let view = CommitView {
        schema: "qoredb-repair018/logical/v1",
        domain: DOMAIN,
        through,
        positions,
        policy,
    };
    let json = serde_json::to_string(&view).expect("logical view serializes");
    sha256_hex(json.as_bytes())
}

pub fn terms_of(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| word.to_ascii_lowercase())
        .collect()
}

pub fn masked(txn: &FeedTxn, policy: &Policy) -> FeedTxn {
    let mut out = txn.clone();
    for event in &mut out.events {
        if let FeedEvent::Value { key, .. } = event
            && policy.refuses_key(*key)
        {
            *event = FeedEvent::Erased { key: *key };
        }
    }
    out
}

impl State {
    pub fn empty() -> Self {
        Self {
            through: 0,
            attempts: 0,
            positions: vec![],
            receipts: BTreeMap::new(),
            versions: BTreeMap::new(),
            postings: BTreeMap::new(),
            feed: vec![],
            policy: Policy::default(),
            feed_cursor: 0,
            feed_digest: feed_root(),
        }
    }

    pub fn commitment(&self) -> String {
        commitment_of(self.through, &self.positions, &self.policy)
    }

    pub fn hot(&self) -> Self {
        let mut tail = self.clone();
        let cut = super::fixture::BASE_CUT;
        tail.positions.retain(|p| p.position > cut);
        tail.feed.retain(|p| p.position > cut);
        tail.receipts.retain(|_, p| p.receipt.position > cut);
        tail.versions.retain(|_, rows| {
            rows.retain(|p| p.position > cut);
            !rows.is_empty()
        });
        tail.postings.retain(|_, rows| {
            rows.retain(|p| p.position > cut);
            !rows.is_empty()
        });
        tail
    }

    pub fn attach(mut self, tail: Self) -> Result<Self, String> {
        if self.through != super::fixture::BASE_CUT
            || tail.through as usize != self.positions.len() + tail.positions.len()
            || tail
                .receipts
                .keys()
                .any(|id| self.receipts.contains_key(id))
            || tail.feed_cursor > tail.through
        {
            return Err("incompatible cold cut and tail".into());
        }
        self.positions.extend(tail.positions);
        self.feed.extend(tail.feed);
        self.receipts.extend(tail.receipts);
        for (k, rows) in tail.versions {
            self.versions.entry(k).or_default().extend(rows);
        }
        for (k, rows) in tail.postings {
            self.postings.entry(k).or_default().extend(rows);
        }
        self.through = tail.through;
        self.attempts = tail.attempts;
        self.feed_cursor = tail.feed_cursor;
        self.feed_digest = tail.feed_digest;
        self.policy = tail.policy;
        Ok(self)
    }

    pub fn adopt(&self, candidate: &State) -> Result<(), String> {
        if candidate.policy.epoch < self.policy.epoch {
            return Err(format!(
                "stale-restore: epoch {} below {}",
                candidate.policy.epoch, self.policy.epoch
            ));
        }
        if candidate.through > self.through {
            return Err(format!(
                "future-restore: {} beyond {}",
                candidate.through, self.through
            ));
        }
        if candidate.policy != self.policy
            || candidate.positions.len() != candidate.through as usize
            || candidate.positions.len() > self.positions.len()
        {
            return Err("foreign-history".into());
        }
        let prefix = &self.positions[..candidate.positions.len()];
        if prefix != candidate.positions.as_slice() {
            return Err("foreign-history".into());
        }
        Ok(())
    }
}
