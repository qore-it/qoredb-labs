use super::protocol::{MAX_RESPONSE, PreparedTransaction, Request, VERSION};
use super::publication::Publisher;
use super::{MaintenanceOptions, PartitionOptions, maintenance::Maintenance};
use crate::{
    BranchCut, BranchSearchHit, BranchSearchPage, BranchVersion, Cut, Error, OptimisticTransaction,
    Result, SearchPage, Store,
};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub(super) struct Database {
    writer: Arc<Mutex<Store>>,
    publisher: Publisher,
    pub(super) reader: Store,
    pub(super) maintenance: Maintenance,
    serial: bool,
    stopping: AtomicBool,
}

impl Database {
    pub fn new(
        mut store: Store,
        serial: bool,
        group_size: usize,
        policy: MaintenanceOptions,
        partition: Option<PartitionOptions>,
        tier: Option<super::TierOptions>,
    ) -> std::io::Result<Self> {
        store.reset_tier_cache();
        store.reset_pool_counters();
        // Private read facade: same backend and health fence, never exposed as &mut.
        let reader = Store {
            db: store.db.clone(),
            catalog: store.catalog.take(),
            mode: store.mode,
            poisoned: store.poisoned.clone(),
            auditor_active: store.auditor_active.clone(),
            live: OnceLock::new(),
            extents: None,
            tier: store.tier.clone(),
        };
        let maintenance =
            Maintenance::new(policy, partition, tier, &store).map_err(std::io::Error::other)?;
        let writer = Arc::new(Mutex::new(store));
        Ok(Self {
            reader,
            maintenance,
            publisher: Publisher::new(&writer, group_size, serial)?,
            writer,
            serial,
            stopping: AtomicBool::new(false),
        })
    }

    pub(super) fn writer(&self) -> Result<MutexGuard<'_, Store>> {
        self.writer.lock().map_err(|_| Error::NeedsRecovery)
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.maintenance.wake();
    }
    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }

    pub fn poisoned(&self) -> bool {
        self.reader.poisoned.load(Ordering::Acquire)
            || self.writer.is_poisoned()
            || self.publisher.failed()
    }

    pub(super) fn trim_after_drain(mut self) -> Result<()> {
        if self.poisoned() {
            return Err(Error::NeedsRecovery);
        }
        drop(self.publisher);
        drop(self.writer);
        self.reader.trim_after_drain()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[derive(Serialize)]
struct Response<T> {
    v: u8,
    result: T,
}

fn reply(value: impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&Response {
        v: VERSION,
        result: value,
    })
    .map_err(|_| Error::Storage("could not encode response".into()))?;
    if bytes.len() > MAX_RESPONSE {
        return Err(Error::Limit("response exceeds service frame limit"));
    }
    Ok(bytes)
}

#[derive(Default)]
pub(super) struct Session {
    active: Option<OptimisticTransaction>,
    replay: crate::partition::CodeReplay,
}

impl Session {
    fn active(&mut self) -> Result<&mut OptimisticTransaction> {
        self.active
            .as_mut()
            .ok_or(Error::Invalid("no transaction in this session"))
    }

    pub fn dispatch(
        &mut self,
        db: &Database,
        request: Request,
        disconnected: impl Fn() -> bool,
    ) -> Result<Vec<u8>> {
        use Request::*;
        if self.active.is_some()
            && !matches!(
                request,
                TxPoint { .. }
                    | TxRange { .. }
                    | TxSearch { .. }
                    | TxRequire { .. }
                    | TxWrite { .. }
                    | TxPrepare {}
                    | TxCommit {}
                    | TxAbort {}
            )
        {
            return Err(Error::Invalid("finish the active transaction first"));
        }
        match request {
            Shutdown {} => {
                db.stop();
                reply(true)
            }
            Commit { request } => {
                let receipt = db.publisher.submit(&db.writer, request)?;
                db.maintenance.observe_commit(Some(receipt.sequence));
                reply(receipt)
            }
            CommitStats {} => reply(db.publisher.stats()?),
            Maintenance {} => reply(db.maintenance.status(&*db.writer()?)?),
            Partitions {} => reply(db.maintenance.partitions(&*db.writer()?)?),
            Tier {} => reply(db.maintenance.tier_status(&*db.writer()?)?),
            TierReads {} => reply(db.maintenance.tier_reads(&*db.writer()?)?),
            TierProofs {} => reply(db.maintenance.tier_proofs(&*db.writer()?)?),
            TierCache {} => reply(db.reader.tier_cache()?),
            TierMirror {} => reply(db.maintenance.mirror_status(&*db.writer()?)?),
            TierPool {} => reply(db.reader.tier_pool()?),
            TierCode {} => reply(db.reader.tier_code()?),
            CodeScrub {} => {
                let status = db.maintenance.code_scrub(&*db.writer()?)?;
                reply(status)
            }
            CodeScrubReturn { group } => {
                db.maintenance.return_group(&db.reader, group)?;
                reply(true)
            }
            CodePlacement {} => reply(db.reader.code_placement()?),
            CodeWindow {} => reply(db.maintenance.code_window(&*db.writer()?)?),
            CodeExtents {} => reply(db.reader.code_extents()?),
            CodeWorkers {} => reply(db.maintenance.code_workers(&*db.writer()?)?),
            Compaction {} => reply(db.maintenance.compaction(&*db.writer()?)?),
            Packing {} => reply(db.maintenance.packing(&*db.writer()?)?),
            PackingPlan {} => reply(db.maintenance.packing_plan(&*db.writer()?)?),
            Transact { base, request } => {
                let outcome = db.writer()?.transact(base, &request)?;
                db.maintenance.observe_commit(outcome.sequence);
                reply(outcome)
            }
            BranchTransact { base, request } => {
                reply(db.writer()?.branch_transact(&base, &request)?)
            }
            Fork { name, base } => reply(db.writer()?.fork(&name, &base)?),
            Subscribe { name, after } => reply(db.writer()?.subscribe(&name, after)?),
            Subscription { name } => reply(db.writer()?.subscriber(&name)?.status()?),
            Poll {
                name,
                wait_ms,
                limits,
            } => {
                if wait_ms > 60_000 {
                    return Err(Error::Invalid("poll wait exceeds 60000 milliseconds"));
                }
                let subscriber = db.writer()?.subscriber(&name)?;
                let until = Instant::now() + Duration::from_millis(wait_ms);
                loop {
                    let duration = until
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(200));
                    let delivery = subscriber.wait(limits, duration)?;
                    if delivery.token.is_some()
                        || Instant::now() >= until
                        || db.stopping()
                        || disconnected()
                    {
                        return reply(delivery);
                    }
                }
            }
            Ack { name, token } => {
                let subscriber = db.writer()?.subscriber(&name)?;
                reply(subscriber.ack(&token)?)
            }
            TxAbort {} => {
                self.active = None;
                reply(true)
            }
            TxCommit {} => {
                let tx = self
                    .active
                    .take()
                    .ok_or(Error::Invalid("no active transaction"))?;
                let outcome = tx.commit(&mut *db.writer()?)?;
                db.maintenance.observe_commit(outcome.sequence);
                reply(outcome)
            }
            TxPrepare {} => {
                let tx = self
                    .active
                    .take()
                    .ok_or(Error::Invalid("no active transaction"))?;
                tx.request().validate()?;
                reply(PreparedTransaction {
                    base: tx.base(),
                    request: tx.request().clone(),
                })
            }
            read => {
                let guard = if db.serial {
                    Some(db.publisher.serial_read(&db.writer)?)
                } else {
                    None
                };
                let result = self.read(
                    guard.as_deref().unwrap_or(&db.reader),
                    &db.maintenance,
                    read,
                );
                if result.is_err() {
                    // A failed read or invalid write cannot silently shrink a later decision.
                    self.active = None;
                }
                result
            }
        }
    }

    fn read(
        &mut self,
        store: &Store,
        maintenance: &Maintenance,
        request: Request,
    ) -> Result<Vec<u8>> {
        use Request::*;
        match request {
            Info {} => reply(store.info()?),
            CodeReplay { after, ranges } => reply(self.replay.page(store, after, ranges)?),
            Pin { branch, at } => reply(store.branch_pin(&branch, at)?),
            Branches { after, rows } => reply(store.branches(after.as_deref(), rows)?),
            Outcome { id } => reply(store.outcome(&id)?),
            BranchOutcome { branch, id } => reply(store.branch_outcome(&branch, &id)?),
            Point {
                cut,
                entity,
                selector,
            } => {
                let hit = store.branch_point(&cut, &entity, selector)?;
                let response = reply(&hit)?;
                if cut.branch == "main"
                    && cut.branch_id == cut.store_id
                    && let Some(v) = hit
                {
                    maintenance.observe_point(v.version.id.transaction);
                }
                Ok(response)
            }
            Range {
                cut,
                query,
                cursor,
                limits,
            } => reply(store.query_range(&cut, &query, cursor.as_deref(), limits)?),
            History {
                cut,
                entity,
                after,
                limits,
            } => reply(store.branch_history(&cut, &entity, after, limits)?),
            Feed { cut, after, limits } => reply(store.branch_feed(&cut, after, limits)?),
            Audit { cut, after, limits } => reply(store.branch_audit(&cut, after, limits)?),
            Search { cut, text, options } => {
                if cut.branch != "main" {
                    return reply(store.branch_search(&cut, &text, &options)?);
                }
                let main = Cut {
                    store_id: cut.store_id,
                    sequence: cut.sequence,
                };
                if BranchCut::from(main) != cut {
                    return Err(Error::Invalid("wrong main identity"));
                }
                let page = store.search(main, &text, &options)?;
                maintenance.observe(&options, &page);
                reply(main_search(page))
            }
            Begin { id } => {
                let tx = store.begin_transaction(id)?;
                let base = tx.base();
                self.active = Some(tx);
                reply(base)
            }
            TxPoint { entity, selector } => reply(self.active()?.point(store, &entity, selector)?),
            TxRange {
                query,
                cursor,
                limits,
            } => reply(
                self.active()?
                    .query_range(store, &query, cursor.as_deref(), limits)?,
            ),
            TxSearch { text, options } => {
                let page = self.active()?.search(store, &text, &options)?;
                maintenance.observe(&options, &page);
                reply(main_search(page))
            }
            TxRequire { condition } => {
                self.active()?.require(condition)?;
                reply(true)
            }
            TxWrite { mutation } => {
                self.active()?.write(mutation)?;
                reply(true)
            }
            _ => Err(Error::Invalid("not a read operation")),
        }
    }
}

fn main_search(page: SearchPage) -> BranchSearchPage {
    let cut = page.cut.into();
    let items = page
        .items
        .into_iter()
        .map(|hit| BranchSearchHit {
            score: hit.score,
            version: BranchVersion {
                origin: "main".into(),
                origin_id: page.cut.store_id,
                predecessor_origin: hit.version.predecessor.map(|_| "main".into()),
                prior_live_origin: hit.version.prior_live.map(|_| "main".into()),
                version: hit.version,
            },
        })
        .collect();
    BranchSearchPage {
        cut,
        branch: "main".into(),
        selector: page.selector,
        terms: page.terms,
        path: page.path,
        documents: page.documents,
        tokens: page.tokens,
        total_hits: page.total_hits,
        items,
        next: page.next,
        examined: page.examined,
        decoded_bytes: page.decoded_bytes,
    }
}
