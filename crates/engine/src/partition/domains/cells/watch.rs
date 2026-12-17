//! One cancellable maintenance lane. Results are observations, not reusable credit.
use super::*;
use std::sync::{Condvar, Mutex, atomic::Ordering};
use std::thread::{self, JoinHandle};

#[derive(Debug, Serialize)]
pub struct CellPass {
    pub pass: u64,
    pub unavailable: u8,
    pub groups: Vec<CellRun>,
    pub pending: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub survey: Option<crate::CellSurvey>,
}

#[derive(Default)]
struct Status {
    last: Option<Arc<CellPass>>,
    priority: Option<Arc<CellPass>>,
    error: Option<String>,
}

#[derive(Default)]
struct State {
    cancel: AtomicBool,
    status: Mutex<Status>,
    ready: Condvar,
}

pub struct CellMaintenance {
    state: Arc<State>,
    thread: Option<JoinHandle<Result<()>>>,
    media: Arc<Media>,
}

impl DomainStore {
    pub fn maintain_cells(
        &self,
        policy: CellPolicy,
        interval: Duration,
    ) -> Result<CellMaintenance> {
        self.start_cells(policy, interval, None)
    }

    pub fn maintain_priority_cells(
        &self,
        policy: CellPolicy,
        interval: Duration,
        hint: u8,
    ) -> Result<CellMaintenance> {
        if hint > 15 || self.missing() & hint != 0 {
            return Err(Error::Invalid("invalid cell priority"));
        }
        self.start_cells(policy, interval, Some(hint))
    }

    fn start_cells(
        &self,
        policy: CellPolicy,
        interval: Duration,
        hint: Option<u8>,
    ) -> Result<CellMaintenance> {
        policy.validate()?;
        if self.media.cells.is_none()
            || self.missing().count_ones() > 1
            || policy.extents != 4096
            || !(Duration::from_millis(1)..=Duration::from_secs(60)).contains(&interval)
        {
            return Err(Error::Invalid(
                "expected an attached cell layout, full sweeps and 1..60000 ms interval",
            ));
        }
        let state = Arc::new(State::default());
        let shared = state.clone();
        let reader = self.repairer();
        let unavailable = self.missing();
        let active = &self.media.cells.as_ref().expect("cells checked").watching;
        if active.swap(true, Ordering::AcqRel) {
            return Err(Error::Invalid("cell maintenance already active"));
        }
        let handle = thread::Builder::new()
            .name("qoredb-cells".into())
            .spawn(move || {
                let task = shared.run(reader, unavailable, policy, interval, hint);
                if let Err(e) = &task {
                    let mut s = shared.status.lock().unwrap_or_else(|p| p.into_inner());
                    s.error = Some(e.to_string());
                    shared.ready.notify_all();
                }
                task
            })
            .inspect_err(|_| active.store(false, Ordering::Release))?;
        Ok(CellMaintenance {
            state,
            thread: Some(handle),
            media: self.media.clone(),
        })
    }
}

impl State {
    fn run(
        &self,
        reader: DomainRepairer,
        missing: u8,
        policy: CellPolicy,
        interval: Duration,
        hint: Option<u8>,
    ) -> Result<()> {
        let mut pass = 0u64;
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Ok(());
            }
            pass = pass
                .checked_add(1)
                .ok_or(Error::Limit("cell pass overflow"))?;
            let survey = hint
                .map(|mask| reader.survey_cells(if pass == 1 { mask } else { 0 }))
                .transpose()?;
            let priority = survey.as_ref().map_or(0, |s| s.priority);
            let mut groups = Vec::new();
            let mut pending = 15 & !missing;
            for urgent in [true, false] {
                for target in 0..4 {
                    if self.cancel.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if missing & (1 << target) != 0 || (priority & (1 << target) != 0) != urgent {
                        continue;
                    }
                    let report = reader.sweep(target, policy, &self.cancel)?;
                    if self.cancel.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if !report.work.complete {
                        return Err(Error::Corrupt("short automatic sweep"));
                    }
                    groups.push(report);
                    pending &= !(1 << target);
                }
                if urgent && survey.is_some() {
                    let mut s = self.status.lock().map_err(|_| Error::NeedsRecovery)?;
                    s.priority = Some(Arc::new(CellPass {
                        pass,
                        unavailable: missing,
                        groups: groups.clone(),
                        pending,
                        survey: survey.clone(),
                    }));
                    self.ready.notify_all();
                }
            }
            {
                let mut s = self.status.lock().map_err(|_| Error::NeedsRecovery)?;
                s.last = Some(Arc::new(CellPass {
                    pass,
                    unavailable: missing,
                    groups,
                    pending,
                    survey,
                }));
                self.ready.notify_all();
            }
            let start = Instant::now();
            while start.elapsed() < interval && !self.cancel.load(Ordering::Acquire) {
                thread::park_timeout(interval.saturating_sub(start.elapsed()));
            }
        }
    }
}

impl CellMaintenance {
    /// Wait for a later complete observation, never a partial sweep.
    pub fn wait_after(&self, after: u64, timeout: Duration) -> Result<Option<Arc<CellPass>>> {
        self.wait(after, timeout, |s| s.last.as_ref())
    }

    /// A receipt for the priority subset only. `pending` groups still need a sweep.
    pub fn wait_priority_after(
        &self,
        after: u64,
        timeout: Duration,
    ) -> Result<Option<Arc<CellPass>>> {
        self.wait(after, timeout, |s| s.priority.as_ref())
    }

    fn wait(
        &self,
        after: u64,
        timeout: Duration,
        select: fn(&Status) -> Option<&Arc<CellPass>>,
    ) -> Result<Option<Arc<CellPass>>> {
        if timeout > Duration::from_secs(600) {
            return Err(Error::Invalid("cell wait over 600 seconds"));
        }
        let s = self.state.status.lock().map_err(|_| Error::NeedsRecovery)?;
        let (s, _) = self
            .state
            .ready
            .wait_timeout_while(s, timeout, |s| {
                s.error.is_none() && select(s).is_none_or(|p| p.pass <= after)
            })
            .map_err(|_| Error::NeedsRecovery)?;
        if let Some(error) = &s.error {
            return Err(Error::Storage(error.clone()));
        }
        Ok(select(&s).filter(|p| p.pass > after).cloned())
    }

    fn finish(&mut self) -> Result<()> {
        self.state.cancel.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            handle.thread().unpark();
            let result = handle.join();
            self.media
                .cells
                .as_ref()
                .expect("cell binding")
                .watching
                .store(false, Ordering::Release);
            result.map_err(|_| Error::NeedsRecovery)??;
        }
        Ok(())
    }

    pub fn stop(mut self) -> Result<()> {
        self.finish()
    }
}

impl Drop for CellMaintenance {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
