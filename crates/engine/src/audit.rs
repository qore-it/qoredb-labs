use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use redb::{Database, ReadTransaction};
use serde::Serialize;

use crate::commit::guarded;
use crate::error::StorageResult;
use crate::read::{check_after, feed_frames, history_endpoint, snapshot_at};
use crate::schema::{ENTITIES, HISTORY, REQUESTS, TIME};
use crate::two_unit::Extents;
use crate::{
    CommitRequest, Cut, Error, Mutation, PageLimits, Result, Store, StoreId, Transaction,
    observe_health,
};

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct AuditPage {
    pub cut: Cut,
    pub after: u64,
    pub next: Option<u64>,
    pub transactions: usize,
    pub events: usize,
    pub logical_payload_bytes: u64,
    pub decoded_bytes: usize,
}

/// One read-only audit lease from a live store. It holds no transaction or
/// authority lock while idle.
pub struct AuditReader {
    db: Weak<Database>,
    store_id: StoreId,
    poisoned: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    extents: Option<Arc<Extents>>,
    tier: Option<crate::tier::Tier>,
}

impl Drop for AuditReader {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

impl AuditReader {
    pub fn store_id(&self) -> StoreId {
        self.store_id
    }

    pub fn audit_page(&mut self, cut: Cut, after: u64, limits: PageLimits) -> Result<AuditPage> {
        let db = self
            .db
            .upgrade()
            .ok_or(Error::Invalid("audit source is closed"))?;
        let page = observe_health(&self.poisoned, || {
            audit_at(
                &db,
                self.extents.as_deref(),
                self.tier.as_ref(),
                cut,
                after,
                limits,
            )
        })?;
        crate::require_health(&self.poisoned)?;
        Ok(page)
    }
}

impl Store {
    /// Attaches one separately usable audit reader to this store.
    pub fn audit_reader(&self) -> Result<AuditReader> {
        let store_id = self.info()?.store_id;
        self.auditor_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Limit("an audit reader is already attached"))?;
        Ok(AuditReader {
            db: Arc::downgrade(&self.db),
            store_id,
            poisoned: Arc::clone(&self.poisoned),
            active: Arc::clone(&self.auditor_active),
            extents: self.extents.clone(),
            tier: self.tier.clone(),
        })
    }

    pub fn audit_page(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<AuditPage> {
        self.observe(|| {
            audit_at(
                &self.db,
                self.extents.as_deref(),
                self.tier.as_ref(),
                cut,
                after,
                limits,
            )
        })
    }
}

fn audit_at(
    db: &Database,
    extents: Option<&Extents>,
    tier: Option<&crate::tier::Tier>,
    cut: Cut,
    after: u64,
    limits: PageLimits,
) -> Result<AuditPage> {
    limits.validate()?;
    check_after(cut, after)?;
    let tx = snapshot_at(db, cut)?;
    let info = crate::schema::read_info(&tx)?;
    guarded::check_registry(&tx, info)?;
    let frames = crate::partition::Frames::open(&tx, tier)?;
    let feed = feed_frames(&frames, extents, cut, after, limits)?;
    frames.audit(after, feed.next.unwrap_or(cut.sequence))?;
    crate::search::verify_page(&tx, &feed.items)?;
    let transactions = feed.items.len();
    let (events, logical_payload_bytes) = verify_groups(&tx, feed.items)?;
    crate::schema::time::indexed(&tx, info)?;
    Ok(AuditPage {
        cut,
        after,
        next: feed.next,
        transactions,
        events,
        logical_payload_bytes,
        decoded_bytes: feed.decoded_bytes,
    })
}

pub(crate) fn verify_groups(
    tx: &ReadTransaction,
    groups: Vec<Transaction>,
) -> Result<(usize, u64)> {
    let entities = tx.open_table(ENTITIES).storage()?;
    let history = tx.open_table(HISTORY).storage()?;
    let time = tx.open_table(TIME).storage()?;
    let requests = tx.open_table(REQUESTS).storage()?;
    let mut events = 0;
    let mut bytes = 0;
    for group in groups {
        let count = group.events.len();
        let mut mutations = Vec::with_capacity(count);
        for event in group.events {
            let key = event.entity.as_str();
            let seq = group.sequence;
            let ordinal = event.id.ordinal;
            let entity = entities
                .get(key)
                .storage()?
                .ok_or(Error::Corrupt("audit: entity index entry missing"))?;
            let (first, last, latest_ordinal, _, _) = entity.value();
            let time_matches = match event.event_time {
                Some(effective) => time
                    .get((key, effective, seq))
                    .storage()?
                    .is_some_and(|entry| entry.value() == ordinal),
                None => true,
            };
            if !(first..=last).contains(&seq)
                || first == 0
                || (last == seq && latest_ordinal != ordinal)
                || history_endpoint(&history, key, seq - 1, true)? != event.predecessor
                || !history
                    .get((key, seq))
                    .storage()?
                    .is_some_and(|entry| entry.value() == ordinal)
                || !time_matches
            {
                return Err(Error::Corrupt("audit: version and index disagree"));
            }
            bytes += event.operation.payload().map_or(0, str::len) as u64;
            mutations.push(Mutation {
                entity: event.entity,
                event_time: event.event_time,
                operation: event.operation,
            });
        }
        let intent = CommitRequest {
            request_id: group.request_id,
            mutations,
        };
        let row = requests
            .get(intent.request_id.as_str())
            .storage()?
            .ok_or(Error::Corrupt("audit: retry index and authority disagree"))?;
        guarded::check_commit(tx, group.store_id, group.sequence, &intent, row.value())?;
        events += count;
    }
    Ok((events, bytes))
}

#[cfg(test)]
mod tests;
