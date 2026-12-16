//! Fresh consecutive transactions with individual or shared physical commits.

use std::collections::BTreeSet;
use std::time::Instant;

use redb::{ReadableDatabase, ReadableTable, WriteTransaction};

use crate::error::StorageResult;
use crate::schema::{self, REQUESTS};
use crate::{CommitRequest, Cut, Error, Result, Store, StoreInfo, observe_health, require_health};

use super::{add, publish_default_position, request_digest, validate};

pub(crate) const MAX_SERIES: usize = 8;

/// Wall time in durable commits, not staging.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct SeriesCost {
    pub commits: u64,
    pub commit_us: u64,
}

impl Store {
    /// The service owns the writer. Admit ready followers before the final header.
    pub(crate) fn publish_group(
        &mut self,
        requests: &mut Vec<CommitRequest>,
        ready: impl Iterator<Item = CommitRequest>,
    ) -> Result<Cut> {
        let mut late = Vec::new();
        let mut ready = ready.take(MAX_SERIES.saturating_sub(requests.len()));
        let result = observe_health(&self.poisoned, || {
            self.publish_series_inner(None, requests, true, &mut |_| Ok(()), |tx, info| {
                for request in &mut ready {
                    late.push(request);
                    let next = late.last().expect("just admitted");
                    let bytes = validate(next)?;
                    // This table includes earlier members of this uncommitted group.
                    if tx
                        .open_table(REQUESTS)
                        .storage()?
                        .get(next.request_id.as_str())
                        .storage()?
                        .is_some()
                    {
                        return Err(Error::Invalid("series requires fresh request IDs"));
                    }
                    let seq = add(info.head, 1)?;
                    publish_default_position(tx, next, info, seq, request_digest(next)?, bytes)?;
                }
                Ok(())
            })
            .map(|(base, _)| base)
        });
        // A refusal, rollback or uncertain outcome also belongs to the admitted suffix.
        requests.append(&mut late);
        result
    }

    /// `before_sync` receives the last zero-based index in each physical commit.
    #[cfg(any(feature = "quorum", test))]
    pub(crate) fn publish_series(
        &mut self,
        base: Cut,
        requests: &[CommitRequest],
        grouped: bool,
        mut before_sync: impl FnMut(usize) -> Result<()>,
    ) -> Result<SeriesCost> {
        observe_health(&self.poisoned, || {
            self.publish_series_inner(Some(base), requests, grouped, &mut before_sync, |_, _| {
                Ok(())
            })
            .map(|(_, cost)| cost)
        })
    }

    fn publish_series_inner(
        &self,
        expected: Option<Cut>,
        requests: &[CommitRequest],
        grouped: bool,
        before_sync: &mut impl FnMut(usize) -> Result<()>,
        mut extend: impl FnMut(&WriteTransaction, &mut StoreInfo) -> Result<()>,
    ) -> Result<(Cut, SeriesCost)> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "series publication requires a one-file store",
            ));
        }
        if !(1..=MAX_SERIES).contains(&requests.len()) {
            return Err(Error::Limit("series must contain 1..=8 positions"));
        }
        let mut intents = Vec::with_capacity(requests.len());
        let mut payloads = Vec::with_capacity(requests.len());
        for request in requests {
            payloads.push(validate(request)?);
            intents.push(request_digest(request)?);
        }
        let read = self.db.begin_read().storage()?;
        let mut info = schema::read_info(&read)?;
        super::guarded::check_registry(&read, info)?;
        let base = Cut {
            store_id: info.store_id,
            sequence: info.head,
        };
        if expected.is_some_and(|cut| cut != base) {
            return Err(Error::Invalid("series base must be the current store head"));
        }
        {
            let known = read.open_table(REQUESTS).storage()?;
            let mut seen = BTreeSet::new();
            for request in requests {
                if !seen.insert(request.request_id.as_str()) {
                    return Err(Error::Invalid("series repeats a request ID"));
                }
                if known.get(request.request_id.as_str()).storage()?.is_some() {
                    return Err(Error::Invalid(
                        "series requires request IDs that are not yet published",
                    ));
                }
            }
        }
        drop(read);
        let mut commits = 0u64;
        let mut commit_us = 0u64;
        let width = if grouped { requests.len() } else { 1 };
        for (part, chunk) in requests.chunks(width).enumerate() {
            let tx = self.begin_write()?;
            let first = part * width;
            let staged = chunk
                .iter()
                .enumerate()
                .try_for_each(|(offset, request)| {
                    let index = first + offset;
                    let sequence = add(info.head, 1)?;
                    publish_default_position(
                        &tx,
                        request,
                        &mut info,
                        sequence,
                        intents[index],
                        payloads[index],
                    )?;
                    Ok(())
                })
                .and_then(|()| extend(&tx, &mut info))
                .and_then(|()| schema::write_info(&tx, info))
                .and_then(|()| before_sync(first + chunk.len() - 1))
                .and_then(|()| require_health(&self.poisoned));
            if let Err(error) = staged {
                // A caller may isolate a bad request only after a confirmed rollback.
                tx.abort().storage()?;
                return Err(error);
            }
            #[cfg(test)]
            if grouped {
                reach(CrashPoint::BeforeGroupCommit);
            }
            let started = Instant::now();
            tx.commit()
                .map_err(|error| Error::OutcomeUnknown(error.to_string()))?;
            commits += 1;
            commit_us = commit_us.saturating_add(micros(started));
            #[cfg(test)]
            if grouped {
                reach(CrashPoint::BeforeGroupAck);
                if FAIL_HEALTH.replace(false) {
                    self.poisoned
                        .store(true, std::sync::atomic::Ordering::Release);
                }
            } else {
                reach(CrashPoint::AfterScalarCommit(first));
            }
            if require_health(&self.poisoned).is_err() {
                return Err(Error::OutcomeUnknown(
                    "store was poisoned by concurrent audit around durable commit".into(),
                ));
            }
            self.notify_subscribers(info.head);
        }
        Ok((base, SeriesCost { commits, commit_us }))
    }
}

fn micros(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Test-only abrupt exit points used by the child-process crash cases.
#[cfg(test)]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum CrashPoint {
    /// All grouped positions are staged and the callback has returned.
    BeforeGroupCommit,
    BeforeGroupAck,
    /// The scalar physical commit for this zero-based position has completed.
    AfterScalarCommit(usize),
}

#[cfg(test)]
thread_local! {
    static CRASH: std::cell::Cell<Option<CrashPoint>> = const { std::cell::Cell::new(None) };
    static FAIL_HEALTH:std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn fail_group_health_after_sync() {
    FAIL_HEALTH.set(true);
}

#[cfg(test)]
pub(crate) fn arm(point: CrashPoint) {
    CRASH.set(Some(point));
}

#[cfg(test)]
fn reach(point: CrashPoint) {
    if CRASH.get() == Some(point) {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests;
