//! Generated mixed records, their corpus replay and every predicted answer.
use crate::bench_server::matched::Result;
use crate::bench_server::protocol::{CommitRequest, Mutation, Operation, StoreId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Search tokens carried only by the generated mixed records.
pub(super) const TOKENS: [&str; 3] = ["zqmixeda41", "zqmixedb52", "zqmixedc63"];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) struct Id {
    pub transaction: u64,
    pub ordinal: u16,
}

impl Id {
    pub(super) fn key(self) -> String {
        format!("{}:{}", self.transaction, self.ordinal)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Op {
    Put { payload: String },
    Delete { reason: String },
    Restore { payload: String },
}

impl Op {
    fn of(operation: &Operation) -> Self {
        match operation {
            Operation::Put { payload } => Self::Put {
                payload: payload.clone(),
            },
            Operation::Delete { reason } => Self::Delete {
                reason: reason.clone(),
            },
            Operation::Restore { payload } => Self::Restore {
                payload: payload.clone(),
            },
        }
    }

    pub(super) fn payload(&self) -> Option<&str> {
        match self {
            Self::Put { payload } | Self::Restore { payload } => Some(payload),
            Self::Delete { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Version {
    pub id: Id,
    pub entity: String,
    pub event_time: Option<i64>,
    pub predecessor: Option<Id>,
    pub prior_live: Option<Id>,
    pub operation: Op,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Branched {
    pub origin: String,
    pub origin_id: StoreId,
    pub predecessor_origin: Option<String>,
    pub prior_live_origin: Option<String>,
    #[serde(flatten)]
    pub version: Version,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct Order {
    pub main: u64,
    pub serial: u64,
}

/// One committed position with its owner, as `feed` reports it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct FeedTx {
    pub store_id: StoreId,
    pub origin: String,
    pub origin_id: StoreId,
    pub order: Order,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<Branched>,
}

/// One main position as the transaction feed and a delivery report it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct WireTx {
    pub store_id: StoreId,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<Version>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Event {
    pub entity: String,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Commit {
    pub kind: String,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<Event>,
}

impl Commit {
    pub(super) fn request(&self) -> CommitRequest {
        CommitRequest {
            request_id: self.request_id.clone(),
            mutations: self
                .events
                .iter()
                .map(|e| Mutation {
                    entity: e.entity.clone(),
                    event_time: None,
                    operation: Operation::Put {
                        payload: body(&self.kind, &e.entity, self.sequence, &e.token),
                    },
                })
                .collect(),
        }
    }
}

/// The generated body; `verify` rebuilds it from the same four inputs.
pub(super) fn body(kind: &str, entity: &str, sequence: u64, token: &str) -> String {
    let line = format!("{kind} token {token} entity {entity} position {sequence} ");
    line.repeat(3)
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

fn count(text: &str) -> u64 {
    words(text).count() as u64
}

#[derive(Clone)]
pub(super) struct Doc {
    pub id: Id,
    pub branched: Branched,
    pub tokens: u64,
}

/// Every live version of one lineage, keyed by entity.
#[derive(Clone)]
pub(super) struct Corpus {
    pub store: StoreId,
    pub docs: BTreeMap<String, Doc>,
}

impl Corpus {
    pub(super) fn seeded(store: StoreId, writes: &[CommitRequest]) -> Self {
        let mut corpus = Self {
            store,
            docs: BTreeMap::new(),
        };
        for (i, write) in writes.iter().enumerate() {
            let m = &write.mutations[0];
            let id = Id {
                transaction: i as u64 + 1,
                ordinal: 0,
            };
            let payload = m.operation.payload().expect("generated put");
            corpus.insert(id, &m.entity, payload, ("main", store));
        }
        corpus
    }

    fn insert(&mut self, id: Id, entity: &str, payload: &str, origin: (&str, StoreId)) {
        let previous = self
            .docs
            .get(entity)
            .map(|d| (d.id, d.branched.origin.clone()));
        let branched = Branched {
            origin: origin.0.into(),
            origin_id: origin.1,
            predecessor_origin: previous.as_ref().map(|(_, o)| o.clone()),
            prior_live_origin: None,
            version: Version {
                id,
                entity: entity.into(),
                event_time: None,
                predecessor: previous.map(|(p, _)| p),
                prior_live: None,
                operation: Op::Put {
                    payload: payload.into(),
                },
            },
        };
        self.docs.insert(
            entity.into(),
            Doc {
                id,
                branched,
                tokens: count(payload),
            },
        );
    }

    pub(super) fn apply(&mut self, commit: &Commit, origin: (&str, StoreId)) -> Vec<Branched> {
        commit
            .events
            .iter()
            .enumerate()
            .map(|(ordinal, event)| {
                let id = Id {
                    transaction: commit.sequence,
                    ordinal: ordinal as u16,
                };
                let payload = body(&commit.kind, &event.entity, commit.sequence, &event.token);
                self.insert(id, &event.entity, &payload, origin);
                self.docs[event.entity.as_str()].branched.clone()
            })
            .collect()
    }

    pub(super) fn point(&self, entity: &str) -> Option<Branched> {
        self.docs.get(entity).map(|d| d.branched.clone())
    }

    pub(super) fn range(&self, prefix: &str) -> Vec<String> {
        self.docs
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, d)| format!("{k}@{}", d.id.key()))
            .collect()
    }

    /// The ranked scan answer over the latest version of every entity.
    pub(super) fn answer(&self, text: &str) -> Answer {
        let terms: Vec<String> = words(text).collect::<BTreeSet<_>>().into_iter().collect();
        let documents = self.docs.len() as u64;
        let tokens: u64 = self.docs.values().map(|d| d.tokens).sum();
        let mut hits = Vec::new();
        for (entity, doc) in &self.docs {
            let Some(payload) = doc.branched.version.operation.payload() else {
                continue;
            };
            let mut seen = BTreeSet::new();
            let mut frequency = 0u64;
            for word in words(payload) {
                if terms.contains(&word) {
                    seen.insert(word);
                    frequency += 1;
                }
            }
            if seen.len() != terms.len() {
                continue;
            }
            let numerator = 4 * frequency as u128 * tokens as u128;
            let denominator =
                numerator + tokens as u128 + 3 * doc.tokens as u128 * documents as u128;
            hits.push(Hit {
                entity: entity.clone(),
                id: doc.id,
                version: doc.branched.clone(),
                numerator: numerator.min(u128::from(u64::MAX)) as u64,
                denominator: denominator.min(u128::from(u64::MAX)) as u64,
            });
        }
        hits.sort_by(|left, right| {
            let a = u128::from(left.numerator) * u128::from(right.denominator);
            let b = u128::from(right.numerator) * u128::from(left.denominator);
            b.cmp(&a)
                .then_with(|| left.entity.cmp(&right.entity))
                .then_with(|| left.id.cmp(&right.id))
        });
        Answer {
            terms,
            documents,
            tokens,
            hits,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub entity: String,
    pub id: Id,
    pub version: Branched,
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Clone, Debug)]
pub(super) struct Answer {
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub hits: Vec<Hit>,
}

#[derive(Serialize)]
pub(super) struct Item<'a> {
    pub version: &'a Branched,
    pub score: Score,
}

#[derive(Serialize)]
pub(super) struct Score {
    pub numerator: u64,
    pub denominator: u64,
}

impl Answer {
    pub(super) fn items(&self, rows: usize) -> Vec<Item<'_>> {
        self.hits
            .iter()
            .take(rows)
            .map(|hit| Item {
                version: &hit.version,
                score: Score {
                    numerator: hit.numerator,
                    denominator: hit.denominator,
                },
            })
            .collect()
    }

    pub(super) fn rank(&self) -> Vec<String> {
        self.hits
            .iter()
            .map(|hit| format!("{}@{}", hit.entity, hit.id.key()))
            .collect()
    }
}

impl WireTx {
    pub(super) fn of(store: StoreId, commit: &Commit, events: &[Branched]) -> Self {
        Self {
            store_id: store,
            sequence: commit.sequence,
            request_id: commit.request_id.clone(),
            events: events.iter().map(|e| e.version.clone()).collect(),
        }
    }
}

impl FeedTx {
    /// The stored transaction: its canonical size is what `feed` charges.
    pub(super) fn charge(&self) -> WireTx {
        WireTx {
            store_id: self.store_id,
            sequence: self.sequence,
            request_id: self.request_id.clone(),
            events: self.events.iter().map(|e| e.version.clone()).collect(),
        }
    }

    pub(super) fn original(
        store: StoreId,
        keys: usize,
        writes: &[CommitRequest],
        i: usize,
    ) -> Self {
        let m = &writes[i].mutations[0];
        let id = |p: usize| Id {
            transaction: p as u64 + 1,
            ordinal: 0,
        };
        let version = Version {
            id: id(i),
            entity: m.entity.clone(),
            event_time: None,
            predecessor: i.checked_sub(keys).map(id),
            prior_live: None,
            operation: Op::of(&m.operation),
        };
        Self {
            store_id: store,
            origin: "main".into(),
            origin_id: store,
            order: Order {
                main: i as u64 + 1,
                serial: 0,
            },
            sequence: i as u64 + 1,
            request_id: writes[i].request_id.clone(),
            events: vec![Branched {
                origin: "main".into(),
                origin_id: store,
                predecessor_origin: (i >= keys).then(|| "main".to_owned()),
                prior_live_origin: None,
                version,
            }],
        }
    }

    pub(super) fn mixed(store: StoreId, commit: &Commit, events: Vec<Branched>) -> Self {
        Self {
            store_id: store,
            origin: "main".into(),
            origin_id: store,
            order: Order {
                main: commit.sequence,
                serial: 0,
            },
            sequence: commit.sequence,
            request_id: commit.request_id.clone(),
            events,
        }
    }
}

pub(super) fn size(value: &impl Serialize) -> Result<u64> {
    Ok(serde_json::to_vec(value)?.len() as u64)
}

pub(super) fn value<T: Serialize>(input: &T) -> Result<Value> {
    Ok(serde_json::to_value(input)?)
}
