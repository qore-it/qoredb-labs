//! Pure guarded-transaction planning matching ordinary `Store::transact`.
//!
//! `validate` performs the ordinary request-shape and size checks before any
//! retry lookup. `decide` evaluates declared conditions in order and then the
//! implicit write-key guards against a pinned, integrity-checked read view. It
//! constructs the durable outcome and, for a commit, the exact versions with
//! transaction-local IDs and lineage. No storage is read or written here.

use super::{Error, Result};

use std::collections::BTreeSet;
use std::io::{self, Write};

use qoredb::{
    Condition, Conflict, Operation, TransactionOutcome, TransactionRequest, TransactionStatus,
    Version, VersionId,
};

const MAX_EXAMINED: usize = 1024;

/// The guard never needs a copy of the event body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Predecessor {
    pub id: VersionId,
    pub deleted: bool,
    pub prior_live: Option<VersionId>,
}

impl From<&Version> for Predecessor {
    fn from(version: &Version) -> Self {
        Self {
            id: version.id,
            deleted: version.operation.is_deleted(),
            prior_live: version.prior_live,
        }
    }
}

/// Read-only view of the current branch at one pinned business head.
pub(super) trait View {
    /// Latest recorded version for `entity`, including a tombstone.
    fn latest(&mut self, entity: &str) -> Result<Option<Predecessor>>;

    /// Latest recorded versions for `[start, end)` in key order, including
    /// tombstones. The implementation charges `remaining` per examined
    /// candidate and refuses exhaustion with `Error::Limit`.
    fn range(&mut self, start: &str, end: &str, remaining: &mut usize) -> Result<Vec<Predecessor>>;
}

/// Validate request shape and limits without consulting storage.
pub(super) fn validate(request: &TransactionRequest) -> Result<()> {
    validate_id(&request.request_id)?;
    validate_conditions(&request.conditions)?;
    if request.conditions.is_empty() && request.mutations.is_empty() {
        return Err(Error::Invalid("transaction has no conditions or writes"));
    }
    if request.mutations.len() > qoredb::MAX_MUTATIONS {
        return Err(Error::Limit("transaction exceeds 256 mutations"));
    }
    check_canonical_size(request)?;
    if !request.mutations.is_empty() {
        validate_mutations(&request.mutations)?;
    }
    Ok(())
}

/// Decide a prevalidated request against `base` and the current branch head.
///
/// Conditions run in declared order and stop at the first conflict. Only after
/// every condition passes are write keys checked, in mutation order. Versions
/// are produced only for a commit; view state is never modified.
pub(super) fn decide(
    view: &mut impl View,
    base: qoredb::Cut,
    head: u64,
    request: &TransactionRequest,
) -> Result<(TransactionOutcome, Vec<Version>)> {
    if base.sequence > head {
        return Err(Error::Invalid(
            "transaction base belongs to another store or the future",
        ));
    }
    let mut remaining = MAX_EXAMINED;
    for (index, condition) in request.conditions.iter().enumerate() {
        let passes = match condition {
            Condition::Unchanged { entity } => {
                unchanged(view.latest(entity)?.as_ref(), base.sequence)
            }
            Condition::Absent { entity } => view.latest(entity)?.is_none(),
            Condition::Version { entity, version } => match view.latest(entity)? {
                Some(current) => current.id == *version && current.id.transaction <= base.sequence,
                None => false,
            },
            Condition::Range { start, end } => {
                let versions = view.range(start, end, &mut remaining)?;
                versions
                    .iter()
                    .all(|version| version.id.transaction <= base.sequence)
            }
            Condition::Empty { start, end } => {
                let versions = view.range(start, end, &mut remaining)?;
                versions
                    .iter()
                    .all(|version| version.id.transaction <= base.sequence && version.deleted)
            }
            Condition::Head {} => head == base.sequence,
        };
        if !passes {
            return Ok((
                non_commit_outcome(
                    base,
                    head,
                    request,
                    TransactionStatus::Conflict,
                    Some(Conflict::Condition { index }),
                ),
                Vec::new(),
            ));
        }
    }

    let mut current = Vec::with_capacity(request.mutations.len());
    for (index, mutation) in request.mutations.iter().enumerate() {
        let latest = view.latest(&mutation.entity)?;
        if !unchanged(latest.as_ref(), base.sequence) {
            return Ok((
                non_commit_outcome(
                    base,
                    head,
                    request,
                    TransactionStatus::Conflict,
                    Some(Conflict::Write { index }),
                ),
                Vec::new(),
            ));
        }
        current.push(latest);
    }

    if request.mutations.is_empty() {
        return Ok((
            non_commit_outcome(base, head, request, TransactionStatus::ReadOnly, None),
            Vec::new(),
        ));
    }

    let sequence = head
        .checked_add(1)
        .ok_or(Error::Limit("store counter exhausted"))?;
    let mut versions = Vec::with_capacity(request.mutations.len());
    for (index, (mutation, latest)) in request.mutations.iter().zip(&current).enumerate() {
        let latest_id = latest.as_ref().map(|version| version.id);
        let live = latest.as_ref().and_then(|version| {
            if version.deleted {
                version.prior_live
            } else {
                Some(version.id)
            }
        });
        if matches!(mutation.operation, Operation::Restore { .. })
            && (latest_id.is_none() || latest_id == live)
        {
            return Err(Error::Invalid(
                "restore requires a currently deleted entity",
            ));
        }
        versions.push(Version {
            id: VersionId {
                transaction: sequence,
                ordinal: index as u16,
            },
            entity: mutation.entity.clone(),
            event_time: mutation.event_time,
            predecessor: latest_id,
            prior_live: if mutation.operation.is_deleted() {
                live
            } else {
                None
            },
            operation: mutation.operation.clone(),
        });
    }
    let outcome = TransactionOutcome {
        store_id: base.store_id,
        request_id: request.request_id.clone(),
        base: Some(base.sequence),
        checked_through: head,
        status: TransactionStatus::Committed,
        sequence: Some(sequence),
        events: request.mutations.len() as u16,
        conflict: None,
    };
    Ok((outcome, versions))
}

fn non_commit_outcome(
    base: qoredb::Cut,
    head: u64,
    request: &TransactionRequest,
    status: TransactionStatus,
    conflict: Option<Conflict>,
) -> TransactionOutcome {
    TransactionOutcome {
        store_id: base.store_id,
        request_id: request.request_id.clone(),
        base: Some(base.sequence),
        checked_through: head,
        status,
        sequence: None,
        events: 0,
        conflict,
    }
}

fn unchanged(latest: Option<&Predecessor>, base: u64) -> bool {
    latest.is_none_or(|version| version.id.transaction <= base)
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > qoredb::MAX_ID_BYTES {
        return Err(Error::Invalid("IDs must have 1..=256 UTF-8 bytes"));
    }
    Ok(())
}

fn validate_conditions(conditions: &[Condition]) -> Result<()> {
    if conditions.len() > qoredb::MAX_MUTATIONS {
        return Err(Error::Limit("transaction exceeds 256 conditions"));
    }
    for condition in conditions {
        match condition {
            Condition::Unchanged { entity } | Condition::Absent { entity } => validate_id(entity)?,
            Condition::Version { entity, version } => {
                validate_id(entity)?;
                if version.transaction == 0 || usize::from(version.ordinal) >= qoredb::MAX_MUTATIONS
                {
                    return Err(Error::Invalid("invalid expected version"));
                }
            }
            Condition::Range { start, end } | Condition::Empty { start, end } => {
                validate_id(start)?;
                validate_id(end)?;
                if start >= end {
                    return Err(Error::Invalid("transaction range must have start < end"));
                }
            }
            Condition::Head {} => {}
        }
    }
    Ok(())
}

fn validate_mutations(mutations: &[qoredb::Mutation]) -> Result<()> {
    if !(1..=qoredb::MAX_MUTATIONS).contains(&mutations.len()) {
        return Err(Error::Invalid("batch must contain 1..=256 mutations"));
    }
    let mut entities = BTreeSet::new();
    let mut body = 0usize;
    for mutation in mutations {
        validate_id(&mutation.entity)?;
        if !entities.insert(mutation.entity.as_str()) {
            return Err(Error::Invalid("an entity occurs twice in a transaction"));
        }
        let bytes = match &mutation.operation {
            Operation::Put { payload } | Operation::Restore { payload } => payload.len(),
            Operation::Delete { reason } => reason.len(),
        };
        if bytes > qoredb::MAX_VALUE_BYTES {
            return Err(Error::Limit("mutation body exceeds 1 MiB"));
        }
        body += bytes + mutation.entity.len();
        if body > qoredb::MAX_BATCH_BYTES {
            return Err(Error::Limit("batch body exceeds 4 MiB"));
        }
    }
    Ok(())
}

struct Bounded {
    written: usize,
}

impl Write for Bounded {
    fn write(&mut self, incoming: &[u8]) -> io::Result<usize> {
        if incoming.len() > qoredb::MAX_FRAME_BYTES - self.written {
            return Err(io::Error::other("frame capacity exceeded"));
        }
        self.written += incoming.len();
        Ok(incoming.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn check_canonical_size(request: &TransactionRequest) -> Result<()> {
    let mut bounded = Bounded { written: 0 };
    serde_json::to_writer(&mut bounded, request)
        .map_err(|_| Error::Limit("canonical JSON exceeds frame limit"))?;
    Ok(())
}

#[cfg(test)]
mod tests;
