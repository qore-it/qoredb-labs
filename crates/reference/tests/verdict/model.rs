use std::collections::{BTreeMap, BTreeSet};

use qoredb::{
    Condition, Conflict as EngineConflict, Mutation, Selector, Store, TransactionRequest, VersionId,
};
use qoredb_goals::synthesis::verdict::{Clause, Conflict as VerdictConflict, Request};

#[derive(Clone)]
pub struct Tx {
    pub id: String,
    pub conditions: Vec<Condition>,
    pub mutations: Vec<Mutation>,
}

impl Tx {
    pub fn new(
        id: impl Into<String>,
        conditions: Vec<Condition>,
        mutations: Vec<Mutation>,
    ) -> Self {
        Self {
            id: id.into(),
            conditions,
            mutations,
        }
    }

    pub fn request(&self) -> TransactionRequest {
        TransactionRequest {
            request_id: self.id.clone(),
            conditions: self.conditions.clone(),
            mutations: self.mutations.clone(),
        }
    }
}

#[derive(Clone)]
pub struct BatchCase {
    pub setup: Vec<Vec<Mutation>>,
    pub base: Option<u64>,
    pub batch: Vec<Tx>,
    pub fallback: bool,
}

#[derive(Clone, Copy, Debug)]
struct KeyFact {
    ever: bool,
    latest: Option<VersionId>,
    deleted: bool,
}

pub struct Facts {
    head: u64,
    base: u64,
    keys: BTreeMap<String, KeyFact>,
}

impl Facts {
    pub fn capture(store: &Store, head: u64, base: u64, keys: &[String]) -> Self {
        let cut = store.pin(Some(head)).unwrap();
        let mut map = BTreeMap::new();
        for key in keys {
            let point = store.point(cut, key, Selector::Latest).unwrap();
            let fact = match point {
                Some(version) => KeyFact {
                    ever: true,
                    latest: Some(version.id),
                    deleted: version.operation.is_deleted(),
                },
                None => KeyFact {
                    ever: false,
                    latest: None,
                    deleted: false,
                },
            };
            map.insert(key.clone(), fact);
        }
        Self {
            head,
            base,
            keys: map,
        }
    }

    fn changed_since_base(&self, entity: &str) -> bool {
        self.keys
            .get(entity)
            .and_then(|fact| fact.latest)
            .is_some_and(|id| id.transaction > self.base)
    }

    fn range_any(&self, start: &str, end: &str, mut test: impl FnMut(&KeyFact) -> bool) -> bool {
        let start = start.to_owned();
        let end = end.to_owned();
        self.keys.range(start..end).any(|(_, fact)| test(fact))
    }

    fn condition_failed(&self, condition: &Condition) -> bool {
        let base = self.base;
        match condition {
            Condition::Unchanged { entity } => self.changed_since_base(entity),
            Condition::Absent { entity } => self.keys.get(entity).is_some_and(|fact| fact.ever),
            Condition::Version { entity, version } => {
                let current = self
                    .keys
                    .get(entity)
                    .and_then(|fact| fact.latest)
                    .is_some_and(|id| id == *version);
                !current || self.changed_since_base(entity)
            }
            Condition::Range { start, end } => self.range_any(start, end, |fact| {
                fact.latest.is_some_and(|id| id.transaction > base)
            }),
            Condition::Empty { start, end } => self.range_any(start, end, |fact| {
                fact.ever && (fact.latest.is_some_and(|id| id.transaction > base) || !fact.deleted)
            }),
            Condition::Head {} => self.head != base,
        }
    }
}

fn invalidates(condition: &Condition, key: &str) -> bool {
    match condition {
        Condition::Unchanged { entity } | Condition::Absent { entity } => entity == key,
        Condition::Version { entity, .. } => entity == key,
        Condition::Range { start, end } | Condition::Empty { start, end } => {
            start.as_str() <= key && key < end.as_str()
        }
        Condition::Head {} => true,
    }
}

fn prior_mask(specs: &[Tx], index: usize, predicate: impl Fn(&str) -> bool) -> u64 {
    let mut prior = 0u64;
    for (earlier_index, earlier) in specs.iter().take(index).enumerate() {
        if earlier.mutations.iter().any(|m| predicate(&m.entity)) {
            assert!(earlier_index < 64, "prior mask overflow at {earlier_index}");
            prior |= 1u64 << earlier_index;
        }
    }
    prior
}

pub fn lower(facts: &Facts, specs: &[Tx]) -> Vec<Request> {
    specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let reads = spec
                .conditions
                .iter()
                .map(|condition| Clause {
                    prior: prior_mask(specs, index, |key| invalidates(condition, key)),
                    failed: facts.condition_failed(condition),
                })
                .collect();
            let writes = spec
                .mutations
                .iter()
                .map(|mutation| {
                    let entity = mutation.entity.as_str();
                    Clause {
                        prior: prior_mask(specs, index, |key| key == entity),
                        failed: facts.changed_since_base(entity),
                    }
                })
                .collect();
            Request { reads, writes }
        })
        .collect()
}

pub fn map_conflict(conflict: EngineConflict) -> VerdictConflict {
    match conflict {
        EngineConflict::Condition { index } => VerdictConflict::Condition(index),
        EngineConflict::Write { index } => VerdictConflict::Write(index),
    }
}

pub fn collect_keys(setup: &[Vec<Mutation>], specs: &[Tx]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for mutations in setup {
        for mutation in mutations {
            keys.insert(mutation.entity.clone());
        }
    }
    for spec in specs {
        for mutation in &spec.mutations {
            keys.insert(mutation.entity.clone());
        }
        for condition in &spec.conditions {
            match condition {
                Condition::Unchanged { entity } | Condition::Absent { entity } => {
                    keys.insert(entity.clone());
                }
                Condition::Version { entity, .. } => {
                    keys.insert(entity.clone());
                }
                Condition::Range { .. } | Condition::Empty { .. } | Condition::Head {} => {}
            }
        }
    }
    keys.into_iter().collect()
}
