//! Optimistic transactions on a single ordinary store. Only successful
//! writes advance the business feed; every decision binds its request ID.

mod builder;
#[cfg(test)]
pub(crate) mod convoy;
#[cfg(test)]
mod crash;
mod predicates;
mod registry;

pub use builder::OptimisticTransaction;
pub(crate) use registry::{check_commit, check_registry};

use crate::error::StorageResult;
use crate::schema::{self, REQUESTS};
use crate::types::validate_id;
use crate::{
    CommitRequest, Cut, Error, MAX_MUTATIONS, Mutation, Result, Store, StoreId, VersionId, frame,
    observe_health, require_health,
};
use redb::ReadableDatabase;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    /// The key, including a missing key or a tombstone, has not changed.
    Unchanged { entity: String },
    /// This exact version must still be the latest one.
    Version { entity: String, version: VersionId },
    /// No version has ever been recorded, even a deletion.
    Absent { entity: String },
    /// No intervening writes in [start, end), including deletes.
    Range { start: String, end: String },
    /// An unchanged range with no live entities.
    Empty { start: String, end: String },
    /// The entire recorded prefix is unchanged.
    Head {},
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionRequest {
    pub request_id: String,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub mutations: Vec<Mutation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionStatus {
    Committed,
    ReadOnly,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Conflict {
    Condition { index: usize },
    Write { index: usize },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionOutcome {
    pub store_id: StoreId,
    pub request_id: String,
    /// None for ordinary unconditional commits.
    pub base: Option<u64>,
    pub checked_through: u64,
    pub status: TransactionStatus,
    pub sequence: Option<u64>,
    pub events: u16,
    pub conflict: Option<Conflict>,
}

impl TransactionRequest {
    pub(crate) fn validate(&self) -> Result<(CommitRequest, usize)> {
        validate_id(&self.request_id)?;
        predicates::validate(&self.conditions)?;
        if self.conditions.is_empty() && self.mutations.is_empty() {
            return Err(Error::Invalid("transaction has no conditions or writes"));
        }
        if self.mutations.len() > MAX_MUTATIONS {
            return Err(Error::Limit("transaction exceeds 256 mutations"));
        }
        frame::canonical_size(self)?;
        let request = CommitRequest {
            request_id: self.request_id.clone(),
            mutations: self.mutations.clone(),
        };
        let payload = if request.mutations.is_empty() {
            0
        } else {
            super::validate(&request)?
        };
        Ok((request, payload))
    }
}

impl Store {
    /// Check the declared read set and every write key against one pinned cut.
    /// A conflict is a durable result, not permission to rebase the same ID.
    pub fn transact(
        &mut self,
        base: Cut,
        request: &TransactionRequest,
    ) -> Result<TransactionOutcome> {
        self.require_ordinary()?;
        observe_health(&self.poisoned, || self.transact_inner(base, request))
    }

    /// Look up an ordinary or guarded decision without submitting a write.
    pub fn outcome(&self, request_id: &str) -> Result<Option<TransactionOutcome>> {
        self.require_ordinary()?;
        validate_id(request_id)?;
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            check_registry(&read, info)?;
            Ok(registry::get(&read, info, request_id, self.tier.as_ref())?
                .map(|(_, result)| result))
        })
    }

    fn require_ordinary(&self) -> Result<()> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "guarded transactions require a one-file store",
            ));
        }
        Ok(())
    }

    fn transact_inner(
        &self,
        base: Cut,
        request: &TransactionRequest,
    ) -> Result<TransactionOutcome> {
        let (body, payload) = request.validate()?;
        let body_hash = super::request_digest(&body)?;
        let intent = registry::digest(base, &request.conditions, body_hash)?;
        let read = self.db.begin_read().storage()?;
        let mut info = schema::read_info(&read)?;
        if base.store_id != info.store_id || base.sequence > info.head {
            return Err(Error::Invalid(
                "transaction base belongs to another store or the future",
            ));
        }
        check_registry(&read, info)?;
        if let Some((prior, result)) =
            registry::get(&read, info, &body.request_id, self.tier.as_ref())?
        {
            if result.base.is_none()
                || prior != registry::binding(intent, &result, body.mutations.len())?
            {
                return Err(Error::RequestConflict);
            }
            require_health(&self.poisoned)?;
            return Ok(result);
        }

        // Store has one exclusive writer. The validation snapshot cannot
        // change between the read and publication through this &mut handle.
        let conflict =
            predicates::validate_reads(&read, info, base.sequence, request, self.tier.as_ref())?;
        let checked_through = info.head;
        let status = if conflict.is_some() {
            TransactionStatus::Conflict
        } else if body.mutations.is_empty() {
            TransactionStatus::ReadOnly
        } else {
            TransactionStatus::Committed
        };
        let (sequence, events) = if status == TransactionStatus::Committed {
            (
                Some(super::add(checked_through, 1)?),
                body.mutations.len() as u16,
            )
        } else {
            (None, 0)
        };
        let result = TransactionOutcome {
            store_id: info.store_id,
            request_id: body.request_id.clone(),
            base: Some(base.sequence),
            checked_through,
            status,
            sequence,
            events,
            conflict,
        };
        let binding = registry::binding(intent, &result, body.mutations.len())?;
        drop(read);
        let tx = self.begin_write()?;
        if let Some(seq) = sequence {
            super::publish_default_position(&tx, &body, &mut info, seq, binding, payload)?;
            schema::write_info(&tx, info)?;
        } else if tx
            .open_table(REQUESTS)
            .storage()?
            .insert(body.request_id.as_str(), (checked_through, binding, 0))
            .storage()?
            .is_some()
        {
            return Err(Error::Corrupt("duplicate transaction decision"));
        }
        registry::record(&tx, &result, request, body_hash)?;
        require_health(&self.poisoned)?;
        #[cfg(test)]
        crash::reach(false);
        tx.commit()
            .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
        #[cfg(test)]
        crash::reach(true);
        if require_health(&self.poisoned).is_err() {
            return Err(Error::OutcomeUnknown(
                "concurrent audit failure during decision".into(),
            ));
        }
        if let Some(seq) = sequence {
            self.notify_subscribers(seq);
        }
        Ok(result)
    }
}
