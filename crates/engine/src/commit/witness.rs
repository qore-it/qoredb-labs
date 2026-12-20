use redb::{ReadTransaction, WriteTransaction};

use crate::{CommitRequest, Receipt, Result, StoreInfo, Transaction};

pub(crate) trait CommitObserver {
    type Output;
    fn observe_frame(&mut self, _stored: &[u8]) -> Result<()> {
        Ok(())
    }
    fn replay(
        &mut self,
        _read: &ReadTransaction,
        _info: StoreInfo,
        _request: &CommitRequest,
        _intent: [u8; 32],
        _transaction: &Transaction,
        _receipt: Receipt,
    ) -> Result<Self::Output>;
    fn written(
        &mut self,
        _tx: &WriteTransaction,
        _info: StoreInfo,
        _request: &CommitRequest,
        _intent: [u8; 32],
        _transaction: &Transaction,
        _receipt: Receipt,
    ) -> Result<Self::Output>;
}

pub(crate) struct Noop;

impl CommitObserver for Noop {
    type Output = Receipt;
    fn replay(
        &mut self,
        _read: &ReadTransaction,
        _info: StoreInfo,
        _request: &CommitRequest,
        _intent: [u8; 32],
        _transaction: &Transaction,
        receipt: Receipt,
    ) -> Result<Receipt> {
        Ok(receipt)
    }
    fn written(
        &mut self,
        _tx: &WriteTransaction,
        _info: StoreInfo,
        _request: &CommitRequest,
        _intent: [u8; 32],
        _transaction: &Transaction,
        receipt: Receipt,
    ) -> Result<Receipt> {
        Ok(receipt)
    }
}

#[cfg(feature = "quorum")]
use redb::{ReadableDatabase, ReadableTable};
#[cfg(feature = "quorum")]
use sha2::{Digest, Sha256};

#[cfg(feature = "quorum")]
use crate::error::StorageResult;
#[cfg(feature = "quorum")]
use crate::frame::RuleCompression;
#[cfg(feature = "quorum")]
use crate::schema::{self, ENTITIES, FRAMES, HISTORY, REQUESTS};
#[cfg(feature = "quorum")]
use crate::{Error, Store, StoreId, VersionId, observe_health};

#[cfg(feature = "quorum")]
impl Store {
    pub(crate) fn commit_witnessed(
        &mut self,
        request: &CommitRequest,
    ) -> Result<(Receipt, FrameWitness)> {
        observe_health(&self.poisoned, || {
            if self.extents.is_some() || self.tier.is_some() {
                return Err(Error::Unsupported(
                    "frame witness requires an ordinary store",
                ));
            }
            let mut observer = WitnessObserver::default();
            self.commit_inner_with(
                request,
                &RuleCompression,
                None,
                super::default_stage,
                &mut observer,
            )
        })
    }
}

#[cfg(feature = "quorum")]
#[derive(Debug)]
pub(crate) struct FrameWitness {
    store_id: StoreId,
    sequence: u64,
    request_id: String,
    request_digest: [u8; 32],
    count: u16,
    frame_bytes: u64,
    frame_digest: [u8; 32],
    entries: Vec<Entry>,
}

#[cfg(feature = "quorum")]
#[derive(Debug)]
struct Entry {
    entity: String,
    ordinal: u16,
    row: schema::EntityRow,
    history: u16,
    oldest: VersionId,
    latest: VersionId,
    predecessor: Option<VersionId>,
}

#[cfg(feature = "quorum")]
#[derive(Clone, Copy)]
struct FrameStamp {
    bytes: u64,
    digest: [u8; 32],
}

#[cfg(feature = "quorum")]
struct Source<'a> {
    head: u64,
    store_id: StoreId,
    sequence: u64,
    request: &'a CommitRequest,
    intent: [u8; 32],
    transaction: &'a Transaction,
    frame_bytes: u64,
    frame_digest: [u8; 32],
}

#[cfg(feature = "quorum")]
#[derive(Default)]
pub(crate) struct WitnessObserver {
    frame: Option<FrameStamp>,
}

#[cfg(feature = "quorum")]
impl CommitObserver for WitnessObserver {
    type Output = (Receipt, FrameWitness);

    fn observe_frame(&mut self, stored: &[u8]) -> Result<()> {
        self.frame = Some(FrameStamp {
            bytes: stored.len() as u64,
            digest: Sha256::digest(stored).into(),
        });
        Ok(())
    }

    fn replay(
        &mut self,
        read: &ReadTransaction,
        info: StoreInfo,
        request: &CommitRequest,
        intent: [u8; 32],
        transaction: &Transaction,
        receipt: Receipt,
    ) -> Result<Self::Output> {
        let frame = self
            .frame
            .take()
            .ok_or(Error::Corrupt("frame witness: replay not observed"))?;
        let source = Source {
            head: info.head,
            store_id: info.store_id,
            sequence: receipt.sequence,
            request,
            intent,
            transaction,
            frame_bytes: frame.bytes,
            frame_digest: frame.digest,
        };
        let entities = read.open_table(ENTITIES).storage()?;
        let history = read.open_table(HISTORY).storage()?;
        let witness = FrameWitness::capture(&source, &entities, &history)?;
        Ok((receipt, witness))
    }

    fn written(
        &mut self,
        tx: &WriteTransaction,
        info: StoreInfo,
        request: &CommitRequest,
        intent: [u8; 32],
        transaction: &Transaction,
        receipt: Receipt,
    ) -> Result<Self::Output> {
        let frame = self
            .frame
            .take()
            .ok_or(Error::Corrupt("frame witness: encoded frame not observed"))?;
        let source = Source {
            head: info.head,
            store_id: info.store_id,
            sequence: receipt.sequence,
            request,
            intent,
            transaction,
            frame_bytes: frame.bytes,
            frame_digest: frame.digest,
        };
        let entities = tx.open_table(ENTITIES).storage()?;
        let history = tx.open_table(HISTORY).storage()?;
        let witness = FrameWitness::capture(&source, &entities, &history)?;
        Ok((receipt, witness))
    }
}

#[cfg(feature = "quorum")]
impl FrameWitness {
    pub(crate) fn sequence(&self) -> u64 {
        self.sequence
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.frame_bytes
    }

    pub(crate) fn verify(&self, ledger: &Store) -> Result<u64> {
        ledger.observe(|| {
            if ledger.extents.is_some() || ledger.tier.is_some() {
                return Err(Error::Unsupported(
                    "frame witness requires an ordinary store",
                ));
            }
            if self.sequence == 0 || self.entries.len() != usize::from(self.count) {
                return Err(Error::Corrupt("frame witness is malformed"));
            }
            let read = ledger.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            if info.store_id != self.store_id {
                return Err(Error::Invalid("frame witness belongs to another store"));
            }
            if self.sequence > info.head {
                return Err(Error::Corrupt(
                    "frame witness position is outside the ledger",
                ));
            }
            let requests = read.open_table(REQUESTS).storage()?;
            let (position, digest, count) = requests
                .get(self.request_id.as_str())
                .storage()?
                .ok_or(Error::Corrupt("frame witness: request index missing"))?
                .value();
            if position != self.sequence || digest != self.request_digest || count != self.count {
                return Err(Error::Corrupt("frame witness: request index disagrees"));
            }
            let frames = read.open_table(FRAMES).storage()?;
            let stored = frames
                .get(self.sequence)
                .storage()?
                .ok_or(Error::Corrupt("frame witness: stored frame missing"))?;
            let bytes = stored.value();
            let actual: [u8; 32] = Sha256::digest(bytes).into();
            if bytes.len() as u64 != self.frame_bytes || actual != self.frame_digest {
                return Err(Error::Corrupt("frame witness: stored frame disagrees"));
            }
            let entities = read.open_table(ENTITIES).storage()?;
            let history = read.open_table(HISTORY).storage()?;
            self.verify_entries(info.head, &entities, &history)?;
            Ok(bytes.len() as u64)
        })
    }

    fn capture<E, H>(source: &Source<'_>, entities: &E, history: &H) -> Result<Self>
    where
        E: ReadableTable<&'static str, schema::EntityRow> + ?Sized,
        H: ReadableTable<(&'static str, u64), u16> + ?Sized,
    {
        let transaction = source.transaction;
        let count = u16::try_from(transaction.events.len())
            .map_err(|_| Error::Corrupt("frame witness: too many events"))?;
        if source.sequence == 0
            || source.head < source.sequence
            || transaction.store_id != source.store_id
            || transaction.sequence != source.sequence
            || transaction.request_id != source.request.request_id
            || count == 0
            || transaction.events.len() != source.request.mutations.len()
            || transaction
                .events
                .iter()
                .zip(&source.request.mutations)
                .any(|(event, mutation)| {
                    event.entity != mutation.entity
                        || event.operation != mutation.operation
                        || event.event_time != mutation.event_time
                })
        {
            return Err(Error::Corrupt(
                "frame witness: transaction identity disagrees",
            ));
        }
        let mut entries = Vec::with_capacity(transaction.events.len());
        for (index, event) in transaction.events.iter().enumerate() {
            let ordinal = u16::try_from(index)
                .map_err(|_| Error::Corrupt("frame witness: too many events"))?;
            let entity = event.entity.as_str();
            let current = VersionId {
                transaction: source.sequence,
                ordinal,
            };
            let row = entities
                .get(entity)
                .storage()?
                .ok_or(Error::Corrupt("frame witness: entity index missing"))?
                .value();
            let history_ordinal = history
                .get((entity, source.sequence))
                .storage()?
                .ok_or(Error::Corrupt("frame witness: history index missing"))?
                .value();
            let oldest = endpoint(history, entity, source.head, false)?.ok_or(Error::Corrupt(
                "frame witness: oldest history endpoint missing",
            ))?;
            let latest = endpoint(history, entity, source.head, true)?.ok_or(Error::Corrupt(
                "frame witness: latest history endpoint missing",
            ))?;
            let predecessor = endpoint(history, entity, source.sequence.saturating_sub(1), true)?;
            let live = if event.operation.is_deleted() {
                event.prior_live
            } else {
                Some(current)
            }
            .map_or((0, 0), |id| (id.transaction, id.ordinal));
            if event.id != current
                || row.0 == 0
                || row.0 > source.sequence
                || row.0 != oldest.transaction
                || row.1 != source.sequence
                || row.2 != ordinal
                || row.3 != live.0
                || row.4 != live.1
                || history_ordinal != ordinal
                || latest != current
                || predecessor != event.predecessor
            {
                return Err(Error::Corrupt(
                    "frame witness: entity and history indexes disagree",
                ));
            }
            entries.push(Entry {
                entity: event.entity.clone(),
                ordinal,
                row,
                history: history_ordinal,
                oldest,
                latest,
                predecessor,
            });
        }
        Ok(Self {
            store_id: source.store_id,
            sequence: source.sequence,
            request_id: source.request.request_id.clone(),
            request_digest: source.intent,
            count,
            frame_bytes: source.frame_bytes,
            frame_digest: source.frame_digest,
            entries,
        })
    }

    fn verify_entries<E, H>(&self, head: u64, entities: &E, history: &H) -> Result<()>
    where
        E: ReadableTable<&'static str, schema::EntityRow> + ?Sized,
        H: ReadableTable<(&'static str, u64), u16> + ?Sized,
    {
        for (index, entry) in self.entries.iter().enumerate() {
            let ordinal = u16::try_from(index)
                .map_err(|_| Error::Corrupt("frame witness: malformed entry"))?;
            let entity = entry.entity.as_str();
            let current = VersionId {
                transaction: self.sequence,
                ordinal,
            };
            let row = entities
                .get(entity)
                .storage()?
                .ok_or(Error::Corrupt("frame witness: entity index missing"))?
                .value();
            let history_ordinal = history
                .get((entity, self.sequence))
                .storage()?
                .ok_or(Error::Corrupt("frame witness: history index missing"))?
                .value();
            let oldest = endpoint(history, entity, head, false)?;
            let latest = endpoint(history, entity, head, true)?;
            let predecessor = endpoint(history, entity, self.sequence.saturating_sub(1), true)?;
            if entry.ordinal != ordinal
                || entry.history != ordinal
                || entry.latest != current
                || entry.row != row
                || history_ordinal != ordinal
                || oldest != Some(entry.oldest)
                || latest != Some(entry.latest)
                || predecessor != entry.predecessor
                || row.0 == 0
                || row.0 != entry.oldest.transaction
                || row.0 > self.sequence
                || row.1 != self.sequence
                || row.2 != ordinal
            {
                return Err(Error::Corrupt(
                    "frame witness: entity and history indexes disagree",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(feature = "quorum")]
fn endpoint<H>(history: &H, entity: &str, through: u64, latest: bool) -> Result<Option<VersionId>>
where
    H: ReadableTable<(&'static str, u64), u16> + ?Sized,
{
    if through == 0 {
        return Ok(None);
    }
    let mut rows = history.range((entity, 1)..=(entity, through)).storage()?;
    let row = if latest {
        rows.next_back()
    } else {
        rows.next()
    };
    Ok(row.transpose().storage()?.map(|(key, ordinal)| VersionId {
        transaction: key.value().1,
        ordinal: ordinal.value(),
    }))
}

#[cfg(all(test, feature = "quorum"))]
mod tests;
