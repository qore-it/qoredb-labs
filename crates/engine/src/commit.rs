use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use redb::{ReadableDatabase, ReadableTable, WriteTransaction};
use sha2::{Digest, Sha256};

use crate::error::StorageResult;
use crate::frame::{self, CompressionPolicy, RuleCompression};
use crate::schema::{self, ENTITIES, FRAMES, HISTORY, REQUESTS, TIME};
use crate::two_unit;
use crate::types::{MAX_BATCH_BYTES, MAX_MUTATIONS, MAX_VALUE_BYTES, validate_id};
use crate::{
    CommitRequest, Error, Mutation, Operation, Receipt, Result, Store, StoreInfo, observe_health,
    require_health,
};
use crate::{Transaction, Version, VersionId};

pub(crate) mod guarded;
mod series;
mod witness;
pub(crate) use series::MAX_SERIES;
#[cfg(any(feature = "quorum", test))]
pub(crate) use series::SeriesCost;
#[cfg(test)]
pub(crate) use series::fail_group_health_after_sync;
#[cfg(feature = "quorum")]
pub(crate) use witness::FrameWitness;
use witness::{CommitObserver, Noop};

/// Optional wall-clock observations of a write attempt, not a durability receipt.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct CommitTiming {
    /// Time in writer acquisition and transaction configuration.
    pub writer_acquire: Option<Duration>,
    /// Time in durable commit, including flush and sync work (not a syscall timer).
    pub durable_commit: Option<Duration>,
}

impl Store {
    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        self.commit_with_policy(request, &RuleCompression)
    }

    pub fn commit_with_policy(
        &mut self,
        request: &CommitRequest,
        policy: &dyn CompressionPolicy,
    ) -> Result<Receipt> {
        observe_health(&self.poisoned, || self.commit_inner(request, policy, None))
    }

    /// Commits with the default policy and records the phases actually entered.
    /// Replays do not enter the writer. Errors do not imply nonpublication.
    pub fn commit_with_timing(
        &mut self,
        request: &CommitRequest,
        timing: &mut CommitTiming,
    ) -> Result<Receipt> {
        *timing = CommitTiming::default();
        observe_health(&self.poisoned, || {
            self.commit_inner(request, &RuleCompression, Some(timing))
        })
    }

    /// Commits through a caller-supplied payload stage on a two-unit store.
    /// The stage receives the store's extents and runs at most once, after the
    /// writer and transaction are prepared; replays return without invoking it.
    pub(crate) fn commit_staged(
        &mut self,
        request: &CommitRequest,
        stage: impl FnOnce(
            &two_unit::Extents,
            &Transaction,
            &dyn CompressionPolicy,
        ) -> Result<(Vec<u8>, u64)>,
    ) -> Result<Receipt> {
        observe_health(&self.poisoned, || {
            if self.extents.is_none() {
                return Err(Error::Invalid("commit staging requires a two-unit store"));
            }
            self.commit_inner_with(request, &RuleCompression, None, stage, &mut Noop)
        })
    }

    fn commit_inner(
        &self,
        request: &CommitRequest,
        policy: &dyn CompressionPolicy,
        timing: Option<&mut CommitTiming>,
    ) -> Result<Receipt> {
        self.commit_inner_with(request, policy, timing, default_stage, &mut Noop)
    }

    fn commit_inner_with<F, O>(
        &self,
        request: &CommitRequest,
        policy: &dyn CompressionPolicy,
        mut timing: Option<&mut CommitTiming>,
        staged: F,
        observer: &mut O,
    ) -> Result<O::Output>
    where
        F: FnOnce(
            &two_unit::Extents,
            &Transaction,
            &dyn CompressionPolicy,
        ) -> Result<(Vec<u8>, u64)>,
        O: CommitObserver,
    {
        let payload_bytes = validate(request)?;
        let intent = request_digest(request)?;
        let read = self.db.begin_read().storage()?;
        let mut info = schema::read_info(&read)?;
        {
            let requests = read.open_table(REQUESTS).storage()?;
            if let Some(entry) = requests.get(request.request_id.as_str()).storage()? {
                let (sequence, expected, events) = entry.value();
                if expected != intent {
                    return Err(Error::RequestConflict);
                }
                let stored =
                    crate::partition::Frames::open(&read, self.tier.as_ref())?.sparse(sequence)?;
                let tx = two_unit::decode(
                    self.extents.as_deref(),
                    stored.value(),
                    info.store_id,
                    sequence,
                )?;
                if sequence > info.head
                    || tx.events.len() != usize::from(events)
                    || tx.request_id != request.request_id
                    || !tx.events.iter().zip(&request.mutations).all(|(a, b)| {
                        a.entity == b.entity
                            && a.operation == b.operation
                            && a.event_time == b.event_time
                    })
                    || tx.events.len() != request.mutations.len()
                {
                    return Err(Error::Corrupt("request outcome does not match authority"));
                }
                let receipt = Receipt {
                    store_id: info.store_id,
                    sequence,
                    events,
                };
                observer.observe_frame(stored.value())?;
                let output = observer.replay(&read, info, request, intent, &tx, receipt)?;
                require_health(&self.poisoned)?;
                return Ok(output);
            }
        }
        drop(read);
        let sequence = add(info.head, 1)?;
        let writer = timing.as_deref_mut().map(|value| &mut value.writer_acquire);
        let tx = time_phase(writer, || self.begin_write())?;
        let transaction = publish_position(
            &tx,
            request,
            &mut info,
            sequence,
            intent,
            payload_bytes,
            |transaction| match &self.extents {
                Some(extents) => {
                    #[cfg(test)]
                    let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::Payload);
                    staged(extents, transaction, policy)
                }
                None => {
                    let stored = frame::encode(transaction, policy)?;
                    observer.observe_frame(&stored)?;
                    let size = stored.len() as u64;
                    Ok((stored, size))
                }
            },
        )?;
        schema::write_info(&tx, info)?;
        let events = transaction.events.len() as u16;
        let receipt = Receipt {
            store_id: info.store_id,
            sequence,
            events,
        };
        let output = observer.written(&tx, info, request, intent, &transaction, receipt)?;

        require_health(&self.poisoned)?;
        #[cfg(test)]
        if self.extents.is_some() {
            two_unit::reach(two_unit::CrashPoint::BeforePublish);
        }
        let durable = timing.map(|value| &mut value.durable_commit);
        time_phase(durable, || {
            #[cfg(test)]
            let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::CatalogCommit);
            tx.commit()
        })
        .map_err(|error| Error::OutcomeUnknown(error.to_string()))?;
        #[cfg(test)]
        if self.extents.is_some() {
            two_unit::reach(two_unit::CrashPoint::AfterPublish);
        }
        if require_health(&self.poisoned).is_err() {
            return Err(Error::OutcomeUnknown(
                "store was poisoned by concurrent audit around durable commit".into(),
            ));
        }
        self.notify_subscribers(sequence);
        Ok(output)
    }
}

fn default_stage(
    extents: &two_unit::Extents,
    transaction: &Transaction,
    policy: &dyn CompressionPolicy,
) -> Result<(Vec<u8>, u64)> {
    extents.stage(transaction, policy)
}

/// Stage one position. The caller writes the final header and commits once per physical batch.
fn publish_position<E>(
    tx: &WriteTransaction,
    request: &CommitRequest,
    info: &mut StoreInfo,
    sequence: u64,
    intent: [u8; 32],
    payload_bytes: usize,
    encode: E,
) -> Result<Transaction>
where
    E: FnOnce(&Transaction) -> Result<(Vec<u8>, u64)>,
{
    let transaction = stage(tx, request, *info, sequence)?;
    let (stored, frame_bytes) = encode(&transaction)?;
    index_position(
        tx,
        request,
        &transaction,
        info,
        intent,
        payload_bytes,
        (&stored, frame_bytes),
    )?;
    Ok(transaction)
}

/// One-file publication inside the caller's durable transaction.
fn publish_default_position(
    tx: &WriteTransaction,
    request: &CommitRequest,
    info: &mut StoreInfo,
    sequence: u64,
    intent: [u8; 32],
    payload_bytes: usize,
) -> Result<Transaction> {
    publish_position(
        tx,
        request,
        info,
        sequence,
        intent,
        payload_bytes,
        |transaction| {
            let stored = frame::encode(transaction, &RuleCompression)?;
            let size = stored.len() as u64;
            Ok((stored, size))
        },
    )
}

fn index_position(
    tx: &WriteTransaction,
    request: &CommitRequest,
    transaction: &Transaction,
    info: &mut StoreInfo,
    intent: [u8; 32],
    payload_bytes: usize,
    frame: (&[u8], u64),
) -> Result<()> {
    let (stored, frame_bytes) = frame;
    let sequence = transaction.sequence;
    let events = transaction.events.len() as u16;
    if tx
        .open_table(FRAMES)
        .storage()?
        .insert(sequence, stored)
        .storage()?
        .is_some()
        || tx
            .open_table(REQUESTS)
            .storage()?
            .insert(request.request_id.as_str(), (sequence, intent, events))
            .storage()?
            .is_some()
    {
        return Err(Error::Corrupt("duplicate transaction or request index key"));
    }
    crate::search::on_commit(tx, transaction)?;
    schema::time::advance(tx, transaction)?;
    info.head = sequence;
    info.events = add(info.events, u64::from(events))?;
    info.logical_payload_bytes = add(info.logical_payload_bytes, payload_bytes as u64)?;
    info.stored_frame_bytes = add(info.stored_frame_bytes, frame_bytes)?;
    Ok(())
}

fn time_phase<T>(slot: Option<&mut Option<Duration>>, work: impl FnOnce() -> T) -> T {
    if let Some(slot) = slot {
        let started = Instant::now();
        let result = work();
        *slot = Some(started.elapsed());
        result
    } else {
        work()
    }
}

impl CommitRequest {
    /// Checks input shape and encoded request size without opening a store.
    /// The returned count excludes tombstone reasons, and is not a retained-byte count.
    pub fn validate_shape(&self) -> Result<usize> {
        let live_payload_bytes = validate(self)?;
        frame::canonical_size(self)?;
        Ok(live_payload_bytes)
    }
}

fn add(base: u64, increment: u64) -> Result<u64> {
    base.checked_add(increment)
        .ok_or(Error::Limit("store counter exhausted"))
}

pub(crate) fn request_digest(request: &CommitRequest) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    digest.update(b"qoredb/request/v1\0");
    digest.update(frame::canonical(request)?);
    Ok(digest.finalize().into())
}

fn validate(request: &CommitRequest) -> Result<usize> {
    validate_id(&request.request_id)?;
    validate_mutations(&request.mutations)
}

fn validate_mutations(mutations: &[Mutation]) -> Result<usize> {
    if !(1..=MAX_MUTATIONS).contains(&mutations.len()) {
        return Err(Error::Invalid("batch must contain 1..=256 mutations"));
    }
    let mut entities = BTreeSet::new();
    let mut body = 0;
    let mut payload = 0;
    for mutation in mutations {
        validate_id(&mutation.entity)?;
        if !entities.insert(mutation.entity.as_str()) {
            return Err(Error::Invalid("an entity occurs twice in a transaction"));
        }
        if mutation.operation.body_bytes() > MAX_VALUE_BYTES {
            return Err(Error::Limit("mutation body exceeds 1 MiB"));
        }
        body += mutation.operation.body_bytes() + mutation.entity.len();
        payload += mutation.operation.payload().map_or(0, str::len);
        if body > MAX_BATCH_BYTES {
            return Err(Error::Limit("batch body exceeds 4 MiB"));
        }
    }
    Ok(payload)
}

fn stage(
    tx: &WriteTransaction,
    request: &CommitRequest,
    info: StoreInfo,
    sequence: u64,
) -> Result<Transaction> {
    let mut entities = tx.open_table(ENTITIES).storage()?;
    let mut history = tx.open_table(HISTORY).storage()?;
    let mut time = tx.open_table(TIME).storage()?;
    let mut events = Vec::with_capacity(request.mutations.len());
    for (ordinal, mutation) in request.mutations.iter().enumerate() {
        let key = mutation.entity.as_str();
        let id = VersionId {
            transaction: sequence,
            ordinal: ordinal as u16,
        };
        let previous = entities.get(key).storage()?.map(|guard| guard.value());
        let previous = Entity::load(previous, info.head)?;
        let version = previous.apply(mutation, id)?;
        let last_live = if version.operation.is_deleted() {
            previous.live
        } else {
            Some(id)
        };
        let first = previous.first.unwrap_or(sequence);
        let (live_tx, live_ordinal) = last_live.map_or((0, 0), |v| (v.transaction, v.ordinal));
        entities
            .insert(key, (first, sequence, id.ordinal, live_tx, live_ordinal))
            .storage()?;
        if history
            .insert((key, sequence), id.ordinal)
            .storage()?
            .is_some()
        {
            return Err(Error::Corrupt("duplicate history key"));
        }
        if let Some(t) = version.event_time
            && time
                .insert((key, t, sequence), id.ordinal)
                .storage()?
                .is_some()
        {
            return Err(Error::Corrupt("duplicate effective-time key"));
        }
        events.push(version);
    }
    Ok(Transaction {
        store_id: info.store_id,
        sequence,
        request_id: request.request_id.clone(),
        events,
    })
}

struct Entity {
    first: Option<u64>,
    latest: Option<VersionId>,
    live: Option<VersionId>,
}

impl Entity {
    fn load(entry: Option<schema::EntityRow>, head: u64) -> Result<Self> {
        let Some((first, transaction, ordinal, live_tx, live_ord)) = entry else {
            return Ok(Self {
                first: None,
                latest: None,
                live: None,
            });
        };
        if !(1..=head).contains(&first)
            || !(first..=head).contains(&transaction)
            || usize::from(ordinal) >= MAX_MUTATIONS
            || (live_tx == 0 && live_ord != 0)
            || (live_tx != 0 && !(first..=transaction).contains(&live_tx))
            || usize::from(live_ord) >= MAX_MUTATIONS
            || (live_tx == transaction && live_ord != ordinal)
        {
            return Err(Error::Corrupt("invalid entity head"));
        }
        Ok(Self {
            first: Some(first),
            latest: Some(VersionId {
                transaction,
                ordinal,
            }),
            live: (live_tx != 0).then_some(VersionId {
                transaction: live_tx,
                ordinal: live_ord,
            }),
        })
    }

    fn apply(&self, input: &Mutation, id: VersionId) -> Result<Version> {
        make_version(input, id, self.latest, self.live)
    }
}

pub(crate) fn make_version(
    input: &Mutation,
    id: VersionId,
    latest: Option<VersionId>,
    live: Option<VersionId>,
) -> Result<Version> {
    if matches!(input.operation, Operation::Restore { .. }) && (latest.is_none() || latest == live)
    {
        return Err(Error::Invalid(
            "restore requires a currently deleted entity",
        ));
    }
    Ok(Version {
        id,
        entity: input.entity.clone(),
        event_time: input.event_time,
        predecessor: latest,
        prior_live: if input.operation.is_deleted() {
            live
        } else {
            None
        },
        operation: input.operation.clone(),
    })
}
