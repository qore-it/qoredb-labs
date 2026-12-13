//! Logical fixture, transaction checks and outcome encoding for Prefix 020.

use crate::store::Workload;
use qoredb_goals::canonical::{canonical_json, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const POSITIONS: u64 = 8;
pub const REPLAY_CAP: u64 = 8;
pub const SERVER_KEY: &str = "qoredb-prefix/server/020";
pub const CLIENT_KEY: &str = "qoredb-prefix/client/020";
pub const UNKNOWN_KEY: &str = "qoredb-prefix/unknown/020";
pub const OBSERVED_INTENT: u64 = 16;
pub const RELEASE_INTENT: u64 = 14;
pub const REPLY_INTENT: u64 = 15;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaseFile {
    pub schema: String,
    pub root: Root,
}

impl BaseFile {
    pub fn new() -> BaseFile {
        BaseFile {
            schema: "qoredb-prefix/base/v1".to_string(),
            root: Root::base(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("base serializes")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub schema: String,
    pub intent: u64,
    pub position: u64,
    pub status: String,
    pub detail: String,
    pub digest: String,
}

impl Reply {
    pub fn of(entry: &Entry) -> Reply {
        Reply {
            schema: "qoredb-prefix/reply/v1".to_string(),
            intent: entry.id,
            position: entry.position,
            status: entry.status.clone(),
            detail: entry.detail.clone(),
            digest: entry.digest(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Add {
        key: String,
        delta: i64,
    },
    Insert {
        range: String,
        key: String,
        value: i64,
        also: String,
        observed_empty_at: u64,
    },
    Observe {
        key: String,
    },
    Fork {
        from: u64,
    },
    Withdraw {
        key: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub position: u64,
    pub id: u64,
    pub op: Op,
    pub auth: String,
}

fn auth_body(intent: &Intent) -> String {
    canonical_json(&(intent.position, intent.id, &intent.op)).expect("intent body serializes")
}

fn auth_of(intent: &Intent, key: &str) -> String {
    sha256_hex(format!("qoredb-prefix/auth/v1\n{key}\n{}", auth_body(intent)).as_bytes())
}

/// Content-bound keyed digest, not a signature: it distinguishes authorized
/// and unknown submitters in this local trial.
pub fn seal(position: u64, id: u64, op: Op, key: &str) -> Intent {
    let mut intent = Intent {
        position,
        id,
        op,
        auth: String::new(),
    };
    intent.auth = auth_of(&intent, key);
    intent
}

pub fn authorized(intent: &Intent, keys: &[&str]) -> bool {
    keys.iter().any(|key| auth_of(intent, key) == intent.auth)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub position: u64,
    pub id: u64,
    pub status: String,
    pub detail: String,
}

impl Entry {
    pub fn digest(&self) -> String {
        sha256_hex(self.detail.as_bytes())
    }
}

/// Encoding of the stored state. The scan oracle shares this encoding but not
/// the transaction validation or application logic.
pub fn state_digest(
    values: &BTreeMap<String, i64>,
    inserted: &[String],
    withdrawn: &BTreeSet<String>,
) -> String {
    sha256_hex(
        canonical_json(&(values, inserted, withdrawn))
            .expect("state serializes")
            .as_bytes(),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Root {
    pub values: BTreeMap<String, i64>,
    pub inserted: Vec<String>,
    pub range_since: BTreeMap<String, u64>,
    pub withdrawn: BTreeSet<String>,
    pub snapshots: BTreeMap<u64, String>,
    pub feed: Vec<Entry>,
    #[serde(default)]
    pub ops: Vec<Intent>,
    pub through: u64,
}

impl Root {
    pub fn base() -> Root {
        Root {
            values: BTreeMap::new(),
            inserted: Vec::new(),
            range_since: BTreeMap::new(),
            withdrawn: BTreeSet::new(),
            snapshots: BTreeMap::new(),
            feed: Vec::new(),
            ops: Vec::new(),
            through: 0,
        }
    }

    pub fn state_sha256(&self) -> String {
        state_digest(&self.values, &self.inserted, &self.withdrawn)
    }

    pub fn feed_sha256(&self) -> String {
        sha256_hex(
            canonical_json(&self.feed)
                .expect("feed serializes")
                .as_bytes(),
        )
    }

    pub fn read(&self, key: &str) -> Option<i64> {
        if self.withdrawn.contains(key) {
            None
        } else {
            Some(*self.values.get(key).unwrap_or(&0))
        }
    }

    pub fn answer(&self, id: u64) -> Option<Entry> {
        self.feed.iter().find(|entry| entry.id == id).cloned()
    }

    pub fn retry(&self, request: &Intent) -> Result<Reply, &'static str> {
        let old = self
            .ops
            .iter()
            .find(|i| i.id == request.id)
            .ok_or("no outcome")?;
        if old != request || !authorized(request, &[SERVER_KEY, CLIENT_KEY]) {
            return Err("retry mismatch");
        }
        let denied = match &old.op {
            Op::Add { key, .. } | Op::Observe { key } => self.withdrawn.contains(key),
            Op::Insert { key, also, .. } => {
                self.withdrawn.contains(key) || self.withdrawn.contains(also)
            }
            _ => false,
        };
        if denied {
            return Err("current policy forbids historical reply");
        }
        self.answer(request.id)
            .map(|v| Reply::of(&v))
            .ok_or("missing receipt")
    }

    fn abort(&self, intent: &Intent, reason: &str) -> Entry {
        Entry {
            position: intent.position,
            id: intent.id,
            status: "aborted".to_string(),
            detail: format!("abort:{reason}"),
        }
    }

    /// Apply one intent against the wave parent. Reads see earlier members of
    /// the same wave; stale observations are judged against the wave parent.
    pub fn apply(&mut self, parent: &Root, intent: &Intent) -> Entry {
        assert_eq!(
            intent.position,
            self.through + 1,
            "positions must be contiguous"
        );
        let entry = match &intent.op {
            Op::Add { key, delta } => {
                let value = self.values.get(key).copied().unwrap_or(0) + delta;
                self.values.insert(key.clone(), value);
                Entry {
                    position: intent.position,
                    id: intent.id,
                    status: "applied".to_string(),
                    detail: format!("add:{key}={value}"),
                }
            }
            Op::Insert {
                range,
                key,
                value,
                also,
                observed_empty_at,
            } => {
                let parent_since = parent.range_since.get(range).copied().unwrap_or(0);
                let current_since = self.range_since.get(range).copied().unwrap_or(0);
                if *observed_empty_at != parent_since || current_since != parent_since {
                    self.abort(intent, "stale-empty-range")
                } else if parent_since != 0 {
                    self.abort(intent, "range-not-empty")
                } else {
                    self.inserted.push(key.clone());
                    self.range_since.insert(range.clone(), intent.position);
                    self.values.insert(key.clone(), *value);
                    let also_value = self.values.get(also).copied().unwrap_or(0) + 1;
                    self.values.insert(also.clone(), also_value);
                    Entry {
                        position: intent.position,
                        id: intent.id,
                        status: "applied".to_string(),
                        detail: format!("insert:{key}={value};{also}={also_value}"),
                    }
                }
            }
            Op::Observe { key } => {
                let detail = match self.read(key) {
                    Some(value) => format!("read:{key}={value}"),
                    None => format!("read:{key}=withdrawn"),
                };
                Entry {
                    position: intent.position,
                    id: intent.id,
                    status: "observed".to_string(),
                    detail,
                }
            }
            Op::Fork { from } => match self.snapshots.get(from) {
                Some(digest) => Entry {
                    position: intent.position,
                    id: intent.id,
                    status: "forked".to_string(),
                    detail: format!("fork:snapshot@{from}={digest}"),
                },
                None => self.abort(intent, "missing-snapshot"),
            },
            Op::Withdraw { key } => {
                self.withdrawn.insert(key.clone());
                Entry {
                    position: intent.position,
                    id: intent.id,
                    status: "withdrawn".to_string(),
                    detail: format!("withdraw:{key}"),
                }
            }
        };
        self.through = intent.position;
        self.snapshots.insert(intent.position, self.state_sha256());
        self.feed.push(entry.clone());
        self.ops.push(intent.clone());
        entry
    }

    pub fn commit(&mut self, members: &[Intent]) -> Vec<Entry> {
        let parent = self.clone();
        members
            .iter()
            .map(|intent| self.apply(&parent, intent))
            .collect()
    }

    pub fn apply_all(&mut self, intents: &[Intent]) -> Vec<Entry> {
        intents
            .iter()
            .map(|intent| {
                let parent = self.clone();
                self.apply(&parent, intent)
            })
            .collect()
    }
}

pub fn common() -> Vec<Intent> {
    vec![
        seal(
            1,
            11,
            Op::Add {
                key: "hot".to_string(),
                delta: 10,
            },
            SERVER_KEY,
        ),
        seal(
            2,
            12,
            Op::Insert {
                range: "idx:".to_string(),
                key: "idx:a".to_string(),
                value: 1,
                also: "meta:count".to_string(),
                observed_empty_at: 0,
            },
            SERVER_KEY,
        ),
        seal(
            3,
            13,
            Op::Insert {
                range: "idx:".to_string(),
                key: "idx:b".to_string(),
                value: 2,
                also: "meta:count".to_string(),
                observed_empty_at: 0,
            },
            SERVER_KEY,
        ),
        seal(
            4,
            14,
            Op::Observe {
                key: "hot".to_string(),
            },
            SERVER_KEY,
        ),
    ]
}

fn tail(delta: i64, key: &str) -> Vec<Intent> {
    vec![
        seal(
            5,
            15,
            Op::Add {
                key: "hot".to_string(),
                delta,
            },
            key,
        ),
        seal(
            6,
            16,
            Op::Observe {
                key: "hot".to_string(),
            },
            key,
        ),
        seal(7, 17, Op::Fork { from: 4 }, key),
        seal(
            8,
            18,
            Op::Withdraw {
                key: "idx:a".to_string(),
            },
            key,
        ),
    ]
}

pub fn server_tail() -> Vec<Intent> {
    tail(7, SERVER_KEY)
}

pub fn client_tail(delta: i64) -> Vec<Intent> {
    tail(delta, CLIENT_KEY)
}

#[cfg(test)]
pub fn unknown_tail() -> Vec<Intent> {
    tail(7, UNKNOWN_KEY)
}

pub fn intents(workload: Workload) -> Vec<Intent> {
    let mut out = common();
    out.extend(match workload {
        Workload::Program => server_tail(),
        Workload::Left => client_tail(7),
        Workload::Right => client_tail(13),
    });
    out
}

pub fn expected(workload: Workload) -> Root {
    let mut root = Root::base();
    root.apply_all(&intents(workload));
    root
}

pub fn protected_prefix() -> Root {
    let mut root = Root::base();
    root.apply_all(&common());
    root
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
