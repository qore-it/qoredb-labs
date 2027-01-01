//! Opt-in worker that audits bounded pages toward the latest published cut.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::{AuditPage, AuditReader, Cut, Error, PageLimits, Result, StoreId};

#[cfg(test)]
pub(crate) mod timing;

/// Maximum accepted spacing between page starts.
const MAX_INTERVAL: Duration = Duration::from_secs(60 * 60);
const WORKER_PANICKED: &str = "audit lane worker panicked";

/// Bounded page budget and minimum spacing between page starts.
///
/// `interval` must be nonzero and at most one hour. It paces page starts; it is
/// not a CPU throttle, an I/O bandwidth cap, or a completion-time promise.
#[derive(Clone, Copy, Debug)]
pub struct AuditBudget {
    pub limits: PageLimits,
    pub interval: Duration,
}

/// A lock-consistent snapshot of lane state.
///
/// `target` is the newest published cut, even after the lane has caught up.
/// `audited_through` advances only after a fully verified page. `pages`,
/// `events`, and `decoded_bytes` count only successful pages. `service_ns` is
/// the time spent inside `audit_page` calls. `peak_lag` is the largest observed
/// `target.sequence - audited_through`, including the initial debt. `failure`
/// is the first worker error; it is never cleared.
#[derive(Clone, Debug, Serialize)]
pub struct AuditProgress {
    pub target: Option<Cut>,
    pub audited_through: u64,
    pub pages: u64,
    pub events: u64,
    pub decoded_bytes: u64,
    pub service_ns: u64,
    pub peak_lag: u64,
    pub in_flight: bool,
    pub failure: Option<String>,
}

/// A running audit worker and its control state.
///
/// `stop` consumes the lane. Dropping it also cancels and joins. Either may
/// wait for one in-progress `audit_page` call, which can block in the
/// filesystem; the lane does not promise a wall-clock bound for that call.
pub struct AuditLane {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    idle: Condvar,
    store_id: StoreId,
    budget: AuditBudget,
}

#[derive(Default)]
struct State {
    #[cfg(test)]
    marks: Option<Vec<timing::Mark>>,
    target: Option<Cut>,
    audited_through: u64,
    pages: u64,
    events: u64,
    decoded_bytes: u64,
    service_ns: u64,
    peak_lag: u64,
    in_flight: bool,
    failure: Option<String>,
    stopped: bool,
    last_start: Option<Instant>,
}

trait AuditSource: Send {
    fn store_id(&self) -> StoreId;
    fn audit_page(&mut self, cut: Cut, after: u64, limits: PageLimits) -> Result<AuditPage>;
}

impl AuditSource for AuditReader {
    fn store_id(&self) -> StoreId {
        AuditReader::store_id(self)
    }

    fn audit_page(&mut self, cut: Cut, after: u64, limits: PageLimits) -> Result<AuditPage> {
        AuditReader::audit_page(self, cut, after, limits)
    }
}

impl AuditLane {
    /// Starts a worker that owns `reader` until stopped or dropped.
    pub fn start(reader: AuditReader, budget: AuditBudget) -> Result<Self> {
        Self::start_with(reader, budget)
    }

    fn start_with<S: AuditSource + 'static>(source: S, budget: AuditBudget) -> Result<Self> {
        validate_budget(budget)?;
        let store_id = source.store_id();
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            idle: Condvar::new(),
            store_id,
            budget,
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("qoredb-audit-lane".to_owned())
            .spawn(move || {
                let _report_panic = ReportPanic(&worker_shared);
                run(source, &worker_shared);
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }

    /// Publishes the newest committed cut to audit toward.
    ///
    /// A cut from another store, a backward cut, or any publish after the
    /// worker has failed is refused. Re-publishing the current target is a
    /// no-op, so a queue of offered cuts collapses to the latest one.
    pub fn publish(&self, cut: Cut) -> Result<()> {
        let mut state = lock(&self.shared.state);
        if cut.store_id != self.shared.store_id {
            return Err(Error::Invalid("audit cut belongs to another store"));
        }
        if state.failure.is_some() {
            return Err(Error::Invalid("audit lane worker has failed"));
        }
        match state.target {
            None => state.target = Some(cut),
            Some(target) if cut.sequence < target.sequence => {
                return Err(Error::Invalid("audit cut moved backward"));
            }
            Some(target) if cut.sequence == target.sequence => return Ok(()),
            Some(_) => state.target = Some(cut),
        }
        state.peak_lag = state
            .peak_lag
            .max(cut.sequence.saturating_sub(state.audited_through));
        drop(state);
        self.shared.idle.notify_all();
        Ok(())
    }

    /// Returns a lock-consistent snapshot without waiting for the worker.
    pub fn progress(&self) -> AuditProgress {
        snapshot(&self.shared)
    }

    /// Cancels the worker, joins it, and returns the final snapshot.
    ///
    /// A worker failure is reported in [`AuditProgress::failure`]; the result
    /// is `Err` only when the worker thread panicked. The call may wait for one
    /// in-progress audit page to return.
    pub fn stop(mut self) -> Result<AuditProgress> {
        self.halt();
        match self.worker.take().map(|worker| worker.join()) {
            None | Some(Ok(())) => Ok(snapshot(&self.shared)),
            Some(Err(_)) => Err(Error::Storage(WORKER_PANICKED.to_owned())),
        }
    }

    fn halt(&self) {
        let mut state = lock(&self.shared.state);
        state.stopped = true;
        drop(state);
        self.shared.idle.notify_all();
    }
}

impl Drop for AuditLane {
    fn drop(&mut self) {
        self.halt();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct ReportPanic<'a>(&'a Shared);

impl Drop for ReportPanic<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            let mut state = lock(&self.0.state);
            state.in_flight = false;
            state.failure.get_or_insert_with(|| WORKER_PANICKED.into());
            drop(state);
            self.0.idle.notify_all();
        }
    }
}

fn run<S: AuditSource>(mut source: S, shared: &Shared) {
    loop {
        let Some((target, after)) = next_page(shared) else {
            return;
        };
        let started = Instant::now();
        let result = source.audit_page(target, after, shared.budget.limits);
        let service = elapsed_ns(started);

        let mut state = lock(&shared.state);
        state.last_start = Some(started);
        state.in_flight = false;
        state.service_ns = state.service_ns.saturating_add(service);
        match result {
            Ok(page) => {
                let through = match check_page(&page, target, after) {
                    Ok(through) => through,
                    Err(reason) => {
                        state.failure = Some(reason.to_owned());
                        drop(state);
                        shared.idle.notify_all();
                        return;
                    }
                };
                state.pages = state.pages.saturating_add(1);
                state.events = state.events.saturating_add(page.events as u64);
                state.decoded_bytes = state
                    .decoded_bytes
                    .saturating_add(page.decoded_bytes as u64);
                state.audited_through = state.audited_through.max(through);
                #[cfg(test)]
                if let Some(marks) = &mut state.marks {
                    marks.push(timing::Mark::credit(started, &page, through));
                    if through == target.sequence {
                        shared.idle.notify_all();
                    }
                }
            }
            Err(error) => {
                state.failure = Some(error.to_string());
                drop(state);
                shared.idle.notify_all();
                return;
            }
        }
        if state.stopped {
            drop(state);
            shared.idle.notify_all();
            return;
        }
    }
}

fn next_page(shared: &Shared) -> Option<(Cut, u64)> {
    let mut state = lock(&shared.state);
    loop {
        if state.stopped {
            return None;
        }
        let Some(target) = state.target else {
            state = wait(&shared.idle, state);
            continue;
        };
        if state.audited_through >= target.sequence {
            state = wait(&shared.idle, state);
            continue;
        }
        if let Some(last) = state.last_start
            && let Some(remaining) = shared.budget.interval.checked_sub(last.elapsed())
            && !remaining.is_zero()
        {
            let (next, _) = shared
                .idle
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
            continue;
        }
        state.in_flight = true;
        return Some((target, state.audited_through));
    }
}

fn validate_budget(budget: AuditBudget) -> Result<()> {
    if budget.interval.is_zero() {
        return Err(Error::Invalid("audit interval must be positive"));
    }
    if budget.interval > MAX_INTERVAL {
        return Err(Error::Invalid("audit interval exceeds one hour"));
    }
    budget.limits.validate()
}

fn check_page(page: &AuditPage, target: Cut, after: u64) -> std::result::Result<u64, &'static str> {
    if page.cut != target {
        return Err("audit page returned another cut");
    }
    if page.after != after {
        return Err("audit page returned another cursor");
    }
    if after >= target.sequence {
        return Err("audit page was scheduled outside its target");
    }
    let through = page.next.unwrap_or(target.sequence);
    if through <= after || through > target.sequence {
        return Err("audit page cursor did not advance within its target");
    }
    let transactions =
        u64::try_from(page.transactions).map_err(|_| "audit page transaction count exceeds u64")?;
    if transactions != through - after {
        return Err("audit page does not cover exactly its cursor interval");
    }
    if page.decoded_bytes == 0 {
        return Err("audit page decoded no frame bytes");
    }
    if page.events < page.transactions {
        return Err("audit page has fewer events than transactions");
    }
    Ok(through)
}

fn snapshot(shared: &Shared) -> AuditProgress {
    let state = lock(&shared.state);
    AuditProgress {
        target: state.target,
        audited_through: state.audited_through,
        pages: state.pages,
        events: state.events,
        decoded_bytes: state.decoded_bytes,
        service_ns: state.service_ns,
        peak_lag: state.peak_lag,
        in_flight: state.in_flight,
        failure: state.failure.clone(),
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wait<'a>(idle: &Condvar, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
    idle.wait(state)
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn elapsed_ns(from: Instant) -> u64 {
    u64::try_from(from.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
