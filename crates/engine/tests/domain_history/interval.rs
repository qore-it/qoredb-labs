use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::rank::{Hit, Region};
use super::{EMPTY_RANGE, Row, View};

type Digest32 = [u8; 32];

fn hash(data: impl Serialize) -> Digest32 {
    Sha256::digest(serde_json::to_vec(&data).unwrap()).into()
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub(super) struct Cut {
    branch: u8,
    through: u64,
    chain: Digest32,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
struct Change {
    before: Row,
    after: Row,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(super) struct Interval {
    start: Cut,
    end: Cut,
    changes: BTreeMap<usize, Change>,
}

impl Interval {
    pub fn then(mut self, next: &Self) -> Option<Self> {
        if self.end != next.start {
            return None;
        }
        for (&key, &change) in &next.changes {
            if let Some(prior) = self.changes.get_mut(&key) {
                if prior.after != change.before {
                    return None;
                }
                prior.after = change.after;
            } else {
                self.changes.insert(key, change);
            }
        }
        self.end = next.end;
        Some(self)
    }

    pub fn omit(&mut self, key: usize) {
        assert!(self.changes.remove(&key).is_some());
    }
}

pub(super) struct History {
    pub rows: View,
    pub cut: Cut,
    pub feed: Vec<Interval>,
}

impl History {
    pub fn new(branch: u8, rows: View) -> Self {
        Self {
            rows,
            cut: Cut {
                branch,
                through: 0,
                chain: hash(("latest-v1", branch, rows)),
            },
            feed: vec![],
        }
    }

    pub fn commit(&mut self, writes: &[(usize, i64, i64)]) -> Interval {
        let start = self.cut;
        let end = Cut {
            through: start.through + 1,
            chain: hash((start, writes)),
            ..start
        };
        let mut changes = BTreeMap::new();
        for &(key, length, frequency) in writes {
            let before = self.rows[key];
            let after = Row::new(end.through, length, frequency);
            assert!(changes.insert(key, Change { before, after }).is_none());
            self.rows[key] = after;
        }
        self.cut = end;
        let step = Interval {
            start,
            end,
            changes,
        };
        self.feed.push(step.clone());
        step
    }

    /// Model a trusted publisher deriving the commitment from the full path.
    pub fn close(&self, from: Cut) -> Closure {
        let mut summary = Interval {
            start: from,
            end: from,
            changes: BTreeMap::new(),
        };
        for step in &self.feed[from.through as usize..] {
            assert_eq!(step.start, summary.end);
            for (&key, change) in &step.changes {
                summary.changes.entry(key).or_insert(*change).after = change.after;
            }
            summary.end = step.end;
        }
        assert_eq!(summary.end, self.cut);
        Closure(hash(summary))
    }
}

pub(super) struct Closure(Digest32);

pub(super) struct Ticket {
    at: Cut,
    rank: Region,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Unavailable,
    Reevaluate,
    EmptyAndRanked {
        at: Cut,
        hit: Hit,
        range_touched: bool,
    },
}

impl Ticket {
    pub fn new(history: &History, winner: usize) -> Self {
        assert!(EMPTY_RANGE.clone().all(|key| !history.rows[key].live()));
        Self {
            at: history.cut,
            rank: Region::new(&history.rows, winner),
        }
    }

    pub fn lift(&self, target: Cut, span: &Interval, trusted: &Closure) -> Answer {
        if self.at != span.start
            || target != span.end
            || self.at.branch != target.branch
            || hash(span) != trusted.0
        {
            return Answer::Unavailable;
        }
        let mut tokens = 0;
        let mut docs = 0;
        let mut range_touched = false;
        for (&key, change) in &span.changes {
            let Change { before, after } = *change;
            if EMPTY_RANGE.contains(&key) {
                range_touched = true;
                if after.live() {
                    return Answer::Reevaluate;
                }
            }
            if before.frequency > 0 || after.frequency > 0 {
                return Answer::Reevaluate;
            }
            tokens += after.length - before.length;
            docs += i64::from(after.live()) - i64::from(before.live());
        }
        match self.rank.rescore(tokens, docs) {
            Some(hit) => Answer::EmptyAndRanked {
                at: target,
                hit,
                range_touched,
            },
            None => Answer::Reevaluate,
        }
    }
}
