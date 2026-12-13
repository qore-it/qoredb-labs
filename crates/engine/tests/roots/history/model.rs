//! Scalar replay with separate effective and recorded time.

use qoredb::roots::{Delivery, Document, Intent, Pin, Receipt, Verdict};
use serde::Serialize;
use std::collections::BTreeMap;

pub fn tag<T: Serialize>(value: &T) -> String {
    qoredb::roots::hash(&serde_json::to_vec(value).expect("json"))
}

#[derive(Clone)]
struct Ver {
    slot: u8,
    ordinal: u8,
    key: u8,
    time: i64,
    text: String,
}

pub struct Model {
    pub pins: Vec<Pin>,
    pub receipts: Vec<Receipt>,
    erased: Option<u8>,
    versions: BTreeMap<u8, Vec<Ver>>,
    events: BTreeMap<u8, Vec<Ver>>,
    commits: Vec<u8>,
}

pub fn replay(domain: &str, through: u8, input: &[Intent]) -> Model {
    assert!(
        input.len() >= through as usize,
        "replay needs every committed intent"
    );
    let mut versions: BTreeMap<u8, Vec<Ver>> = BTreeMap::new();
    let mut events: BTreeMap<u8, Vec<Ver>> = BTreeMap::new();
    let mut receipts = Vec::with_capacity(through as usize);
    let mut commits = Vec::new();
    let mut erased = None;
    let mut policy = 0u8;
    for slot in 1..=through {
        let intent = &input[slot as usize - 1];
        let verdict = if policy > 0 {
            Verdict::Policy
        } else {
            classify(intent, &versions)
        };
        let count = match verdict {
            Verdict::Commit => intent.puts.len() as u8,
            Verdict::Conflict | Verdict::ReadOnly | Verdict::Policy => 0,
        };
        receipts.push(Receipt {
            slot,
            id: intent.id,
            verdict,
            events: count,
        });
        match verdict {
            Verdict::Commit if intent.erase.is_none() => {
                let mut row = Vec::with_capacity(intent.puts.len());
                for (ordinal, put) in intent.puts.iter().enumerate() {
                    let ver = Ver {
                        slot,
                        ordinal: ordinal as u8,
                        key: put.key,
                        time: put.time,
                        text: put.value.clone(),
                    };
                    versions.entry(put.key).or_default().push(ver.clone());
                    row.push(ver);
                }
                events.insert(slot, row);
                commits.push(slot);
            }
            Verdict::Commit => {
                policy = slot;
                erased = intent.erase;
            }
            Verdict::Conflict | Verdict::ReadOnly | Verdict::Policy => {}
        }
    }
    let mut pins = Vec::with_capacity(through as usize + 1);
    let mut commitment = domain.to_string();
    pins.push(Pin {
        domain: domain.to_string(),
        through: 0,
        commitment: commitment.clone(),
        policy,
    });
    for slot in 1..=through {
        let intent = &input[slot as usize - 1];
        commitment = tag(&(&commitment, tag(intent), &receipts[slot as usize - 1]));
        pins.push(Pin {
            domain: domain.to_string(),
            through: slot,
            commitment: commitment.clone(),
            policy,
        });
    }
    Model {
        pins,
        receipts,
        erased,
        versions,
        events,
        commits,
    }
}

/// Every intent observed the same empty parent, so an interval is taken when an
/// earlier committed position put any key inside it.
fn classify(intent: &Intent, versions: &BTreeMap<u8, Vec<Ver>>) -> Verdict {
    if let Some(gap) = &intent.gap
        && versions.range(gap.start..gap.end).next().is_some()
    {
        return Verdict::Conflict;
    }
    if intent.puts.is_empty() && intent.erase.is_none() {
        Verdict::ReadOnly
    } else {
        Verdict::Commit
    }
}

impl Model {
    pub fn point(&self, cut: u8, key: u8, effective: Option<i64>) -> Option<Document> {
        let history = self
            .versions
            .get(&key)?
            .iter()
            .take_while(|v| v.slot <= cut);
        let version = match effective {
            Some(bound) => history.filter(|v| v.time <= bound).max_by_key(|v| v.time),
            None => history.last(),
        }?;
        Some(self.document(version))
    }

    fn document(&self, version: &Ver) -> Document {
        Document {
            slot: version.slot,
            ordinal: version.ordinal,
            key: version.key,
            time: version.time,
            text: if self.erased == Some(version.key) {
                None
            } else {
                Some(version.text.clone())
            },
        }
    }

    pub fn range(&self, cut: u8, start: u8, end: u8, effective: Option<i64>) -> Vec<Document> {
        if start >= end {
            return Vec::new();
        }
        self.versions
            .range(start..end)
            .filter(|(key, _)| self.erased != Some(**key))
            .filter_map(|(key, _)| self.point(cut, *key, effective))
            .collect()
    }

    pub fn rank(&self, cut: u8, term: &str, effective: Option<i64>) -> Vec<(u16, Document)> {
        let mut ranked: Vec<(u16, Document)> = self
            .versions
            .keys()
            .filter_map(|key| {
                let document = self.point(cut, *key, effective)?;
                let count = document
                    .text
                    .as_ref()?
                    .split_whitespace()
                    .filter(|token| *token == term)
                    .count();
                (count > 0).then(|| (count.min(u16::MAX as usize) as u16, document))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.key.cmp(&b.1.key)));
        ranked
    }

    pub fn feed(&self, cut: u8, after: u8, limit: u8) -> Vec<Delivery> {
        self.commits
            .iter()
            .copied()
            .filter(|slot| *slot > after && *slot <= cut)
            .take(limit as usize)
            .map(|slot| Delivery {
                slot,
                id: self.receipts[slot as usize - 1].id,
                changes: self.events[&slot]
                    .iter()
                    .map(|version| self.document(version))
                    .collect(),
            })
            .collect()
    }

    pub fn payload_bytes(&self) -> u64 {
        self.events
            .values()
            .flatten()
            .map(|version| version.text.len() as u64)
            .sum()
    }

    pub fn puts(&self) -> u64 {
        self.events.values().map(|row| row.len() as u64).sum()
    }

    pub fn useful(&self) -> usize {
        self.events
            .values()
            .find_map(|row| row.first().map(|version| version.text.len()))
            .unwrap_or(500)
    }
}
