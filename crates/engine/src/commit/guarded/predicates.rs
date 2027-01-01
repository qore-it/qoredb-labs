use super::super::Entity;
use super::{Condition, Conflict, TransactionRequest};
use crate::error::StorageResult;
use crate::partition::Frames;
use crate::read::{check_endpoint, history_endpoint};
use crate::schema::{ENTITIES, EntityRow, HISTORY};
use crate::types::{MAX_EXAMINED, validate_id};
use crate::{Error, MAX_MUTATIONS, Result, Selector, StoreInfo, frame};
use redb::{ReadOnlyTable, ReadTransaction, ReadableTableMetadata};
use std::ops::Bound::{Excluded, Included};

pub(super) fn interval(start: &str, end: &str) -> Result<()> {
    validate_id(start)?;
    validate_id(end)?;
    if start >= end {
        return Err(Error::Invalid("transaction range must have start < end"));
    }
    Ok(())
}

pub(super) fn validate(conditions: &[Condition]) -> Result<()> {
    if conditions.len() > MAX_MUTATIONS {
        return Err(Error::Limit("transaction exceeds 256 conditions"));
    }
    for condition in conditions {
        match condition {
            Condition::Unchanged { entity } | Condition::Absent { entity } => validate_id(entity)?,
            Condition::Version { entity, version } => {
                validate_id(entity)?;
                if version.transaction == 0 || usize::from(version.ordinal) >= MAX_MUTATIONS {
                    return Err(Error::Invalid("invalid expected version"));
                }
            }
            Condition::Range { start, end } | Condition::Empty { start, end } => {
                interval(start, end)?
            }
            Condition::Head {} => {}
        }
    }
    Ok(())
}

pub(super) struct Validator {
    info: StoreInfo,
    base: u64,
    entities: ReadOnlyTable<&'static str, EntityRow>,
    history: ReadOnlyTable<(&'static str, u64), u16>,
    frames: Frames,
    range_keys: usize,
    decoded: usize,
}

impl Validator {
    pub(super) fn open(
        tx: &ReadTransaction,
        info: StoreInfo,
        base: u64,
        tier: Option<&crate::tier::Tier>,
    ) -> Result<Self> {
        let validator = Self {
            info,
            base,
            entities: tx.open_table(ENTITIES).storage()?,
            history: tx.open_table(HISTORY).storage()?,
            frames: Frames::open(tx, tier)?,
            range_keys: 0,
            decoded: 0,
        };
        if validator.history.len().storage()? != info.events {
            return Err(Error::Corrupt("history coverage differs from event count"));
        }
        Ok(validator)
    }

    #[cfg(test)]
    pub(super) fn charged(&self) -> (usize, usize) {
        (self.range_keys, self.decoded)
    }

    fn entity(&self, key: &str) -> Result<Entity> {
        let indexed = self.entities.get(key).storage()?.map(|e| e.value());
        let endpoint = history_endpoint(&self.history, key, self.info.head, true)?;
        check_endpoint(indexed, endpoint, self.info.head, Selector::Latest)?;
        Entity::load(indexed, self.info.head)
    }

    fn unchanged(&self, entity: &Entity) -> bool {
        entity.latest.is_none_or(|v| v.transaction <= self.base)
    }

    fn range(&mut self, start: &str, end: &str, empty: bool) -> Result<bool> {
        let mut entries = self.entities.range(start..end).storage()?;
        let mut last: Option<String> = None;
        loop {
            // Seek past the entire history of the last key, not one version at a time.
            let lower = last
                .as_deref()
                .map_or(Included((start, 0)), |k| Excluded((k, u64::MAX)));
            let first = self
                .history
                .range((lower, Excluded((end, 0))))
                .storage()?
                .next()
                .transpose()
                .storage()?;
            let row = entries.next().transpose().storage()?;
            let key = match (row, first) {
                (None, None) => return Ok(true),
                (Some((key, value)), Some((first, _)))
                    if first.value() == (key.value(), value.value().0) =>
                {
                    key
                }
                _ => return Err(Error::Corrupt("incomplete transaction range index")),
            };
            if self.range_keys == MAX_EXAMINED {
                return Err(Error::Limit("transaction exceeds range validation budget"));
            }
            self.range_keys += 1;
            let entity = self.entity(key.value())?;
            if !self.unchanged(&entity) {
                return Ok(false);
            }
            if empty {
                let id = entity.latest.ok_or(Error::Corrupt("missing range head"))?;
                if entity.live == Some(id) {
                    return Ok(false);
                }
                let raw = self.frames.sparse(id.transaction)?;
                self.decoded += frame::declared_size(raw.value())?;
                if self.decoded > 64 * 1024 * 1024 {
                    return Err(Error::Limit(
                        "transaction exceeds deletion verification budget",
                    ));
                }
                let group = frame::decode(raw.value(), self.info.store_id, id.transaction)?;
                if !group.events.get(usize::from(id.ordinal)).is_some_and(|v| {
                    v.entity == key.value()
                        && v.operation.is_deleted()
                        && v.prior_live == entity.live
                }) {
                    return Err(Error::Corrupt("range deletion disagrees with authority"));
                }
            }
            last = Some(key.value().to_owned());
        }
    }

    pub(super) fn passes(&mut self, condition: &Condition) -> Result<bool> {
        Ok(match condition {
            Condition::Unchanged { entity } => self.unchanged(&self.entity(entity)?),
            Condition::Absent { entity } => self.entity(entity)?.latest.is_none(),
            Condition::Version { entity, version } => {
                let current = self.entity(entity)?;
                self.unchanged(&current) && current.latest == Some(*version)
            }
            Condition::Range { start, end } => self.range(start, end, false)?,
            Condition::Empty { start, end } => self.range(start, end, true)?,
            Condition::Head {} => self.info.head == self.base,
        })
    }
}

pub(super) fn validate_reads(
    tx: &ReadTransaction,
    info: StoreInfo,
    base: u64,
    request: &TransactionRequest,
    tier: Option<&crate::tier::Tier>,
) -> Result<Option<Conflict>> {
    let mut validator = Validator::open(tx, info, base, tier)?;
    for (index, condition) in request.conditions.iter().enumerate() {
        if !validator.passes(condition)? {
            return Ok(Some(Conflict::Condition { index }));
        }
    }
    for (index, mutation) in request.mutations.iter().enumerate() {
        if !validator.unchanged(&validator.entity(&mutation.entity)?) {
            return Ok(Some(Conflict::Write { index }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommitRequest, Mutation, Operation, Store, StoreOptions};

    #[test]
    fn a_missing_index_entry_cannot_clear_an_empty_range_guard() {
        for lose_history in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let mut store = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
            store
                .commit(&CommitRequest {
                    request_id: "seed".into(),
                    mutations: vec![Mutation {
                        entity: "key".into(),
                        event_time: None,
                        operation: Operation::Put {
                            payload: "value".into(),
                        },
                    }],
                })
                .unwrap();
            let mut tx = store.begin_transaction("empty").unwrap();
            tx.require(Condition::Empty {
                start: "a".into(),
                end: "z".into(),
            })
            .unwrap();
            let broken = store.begin_write().unwrap();
            if lose_history {
                broken
                    .open_table(HISTORY)
                    .unwrap()
                    .remove(("key", 1))
                    .unwrap();
            } else {
                broken.open_table(ENTITIES).unwrap().remove("key").unwrap();
            }
            broken.commit().unwrap();
            assert!(matches!(tx.commit(&mut store), Err(Error::Corrupt(_))));
            assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
        }
    }
}
