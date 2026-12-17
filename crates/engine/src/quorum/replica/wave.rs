//! Private installed catalogs, selected only by the local voter ledger.
use super::*;
use std::{
    path::PathBuf,
    sync::{Mutex, mpsc},
    thread,
    time::Instant,
};

mod catalog;
mod prepare;

use catalog::Catalog;
pub(super) use prepare::Ready;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(in crate::quorum) struct Root {
    pub(in crate::quorum) id: String,
    pub(super) tip: Head,
    pin: Pin,
}

#[derive(Clone, Debug)]
pub struct WavePath {
    pub catalog: String,
    pub pin: Pin,
    pub copy: (Instant, Instant),
    pub build: (Instant, Instant),
    pub install: (Instant, Instant),
    pub verify: (Instant, Instant),
    pub ready: Instant,
    pub copied_file_bytes: u64,
    pub installed_file_bytes: u64,
    pub reflink: bool,
    pub staged: PublicationWork,
    pub validated: u64,
}

pub(super) struct Home {
    dir: PathBuf,
    active: Catalog,
    queue: Option<Queue>,
    batched: bool,
    retired: Vec<BranchStore<Local>>,
    reaped: u64,
    retire_ns: u64,
    pub(super) last: Option<WavePath>,
}

impl Home {
    pub(super) fn open(
        root: &Path,
        state: &Status,
        local: Local,
    ) -> Result<(Self, BranchStore<Local>)> {
        let dir = std::path::absolute(root).map_err(|_| Failure::Unavailable)?;
        let path = catalog::selected(&dir, state.catalog.as_ref().map(|c| c.id.as_str()))?;
        let mut active = Catalog::pin(&path)?;
        let view = BranchStore::open_replica(&path, local)?;
        active.after_write()?;
        Ok((
            Self {
                dir,
                active,
                queue: None,
                batched: false,
                retired: vec![],
                reaped: 0,
                retire_ns: 0,
                last: None,
            },
            view,
        ))
    }

    pub(super) fn cancel(&mut self) {
        self.queue = None;
    }

    pub(super) fn retire(&mut self) {
        if self.retired.is_empty() {
            return;
        }
        let started = Instant::now();
        self.reaped += self.retired.len() as u64;
        self.retired.clear();
        self.retire_ns += started.elapsed().as_nanos() as u64;
    }
    pub(super) fn check(&self) -> Result<()> {
        self.active.check()
    }
    pub(super) fn written(&mut self) -> Result<()> {
        self.active.after_write()
    }
}

struct Queue {
    name: String,
    config: Config,
    term: u64,
    ordinal: u8,
    count: u8,
    front: Option<Box<Ready>>,
    items: Mutex<mpsc::Receiver<Result<Box<Ready>>>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Queue {
    fn drop(&mut self) {
        if let Some(job) = self.worker.take() {
            let _ = job.join();
        }
    }
}

impl Queue {
    fn pop(&mut self) -> Result<Box<Ready>> {
        if let Some(first) = self.front.take() {
            return Ok(first);
        }
        self.items
            .get_mut()
            .map_err(|_| Failure::Unavailable)?
            .recv()
            .map_err(|_| Failure::Unavailable)?
    }
}

impl Replica {
    /// Batches old database handle closes, never their durability or voting.
    pub fn retire_waves_on_flush(&mut self, enabled: bool) -> Result<()> {
        if self.failed
            || !self.closure.carry()
            || self.state.accepted.is_some()
            || self.waves.queue.is_some()
            || !self.waves.retired.is_empty()
        {
            return Err(Failure::Invalid);
        }
        self.waves.batched = enabled;
        Ok(())
    }

    /// Queued handles, handles closed and cumulative time in closes.
    pub fn wave_retirement(&self) -> (usize, u64, u64) {
        (
            self.waves.retired.len(),
            self.waves.reaped,
            self.waves.retire_ns,
        )
    }

    pub fn last_wave(&self) -> Option<&WavePath> {
        self.waves.last.as_ref()
    }

    /// Account for unfinished private installations without creating a vote.
    pub fn abandon_waves(&mut self) -> Result<Vec<WavePath>> {
        if self.failed || self.state.accepted.is_some() {
            return Err(Failure::Unavailable);
        }
        let Some(mut queue) = self.waves.queue.take() else {
            return Ok(Vec::new());
        };
        let mut paths = Vec::new();
        for _ in queue.ordinal..queue.count {
            let mut ready = queue.pop()?;
            ready.check()?;
            paths.push(ready.path);
        }
        Ok(paths)
    }

    pub(super) fn check_selected(&mut self, pin: &Pin) -> Result<()> {
        let Some(root) = self.state.catalog.clone() else {
            return Ok(());
        };
        if root.tip.slot == 0
            || root.tip.slot > pin.through
            || root.tip.slot > self.state.head.slot
            || root.tip != self.head_at(root.tip.slot)?
            || root.pin.domain != self.state.config.domain
            || root.pin.through != root.tip.slot
            || self.view.position(0, 0, root.tip.slot)?.cut != root.pin
        {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }

    pub(super) fn stage_waves(
        &mut self,
        parent: Head,
        inputs: Vec<Vec<tx::Input>>,
    ) -> Result<Value> {
        self.ballot_base(&parent)?;
        let config = self.state.config;
        let term = self.state.term;
        let (name, keys) = service::wave::identify(config, term, &parent, &inputs)?;
        self.waves.cancel();
        self.survey = None;
        let local = self.view.transport().clone();
        let base = self.view.applied();
        let dir = self.waves.dir.clone();
        let copy = prepare::snapshot(&self.waves.active, &dir)?;
        let anchor = parent.clone();
        let count = inputs.len() as u8;
        let (send, items) = mpsc::channel();
        let job = thread::Builder::new()
            .name("qoredb-waves".into())
            .spawn(move || {
                let mut source = copy;
                let mut head = anchor;
                let mut origin = base;
                for (i, (group, ids)) in inputs.into_iter().zip(keys).enumerate() {
                    let mut ready =
                        match prepare::install(source, local.clone(), origin, head, group, ids) {
                            Ok(v) => v,
                            Err(e) => {
                                let _ = send.send(Err(e));
                                return;
                            }
                        };
                    let more = i + 1 < usize::from(count);
                    // Take the next copy before this catalog can acquire a writer.
                    let next = more.then(|| prepare::snapshot(&ready.binding, &dir));
                    origin = ready.view.applied();
                    head = ready.root.tip.clone();
                    ready.path.ready = Instant::now();
                    if send.send(Ok(Box::new(ready))).is_err() {
                        return;
                    }
                    match next {
                        Some(Ok(copy)) => source = copy,
                        Some(Err(e)) => {
                            let _ = send.send(Err(e));
                            return;
                        }
                        None => return,
                    }
                }
            })
            .map_err(|_| Failure::Unavailable)?;
        self.waves.queue = Some(Queue {
            name: name.clone(),
            config,
            term,
            ordinal: 0,
            count,
            front: None,
            items: Mutex::new(items),
            worker: Some(job),
        });
        Ok(Value::Scheduled(parent, name))
    }

    fn pending_wave(&mut self, head: &Head, id: &str, n: u8) -> Result<&mut Queue> {
        self.ballot_base(head)?;
        let origin = self.view.applied();
        let queue = self.waves.queue.as_mut().ok_or(Failure::Stale)?;
        if queue.term != self.state.term
            || queue.config != self.state.config
            || queue.name != id
            || queue.ordinal != n
            || n >= queue.count
        {
            return Err(Failure::Stale);
        }
        if queue.front.is_none() {
            queue.front = Some(queue.pop()?);
        }
        let next = queue.front.as_mut().ok_or(Failure::Stale)?;
        if next.parent != *head || next.origin != origin {
            return Err(Failure::Stale);
        }
        next.check()?;
        Ok(queue)
    }

    pub(super) fn await_wave(&mut self, head: Head, id: String, n: u8) -> Result<Value> {
        self.pending_wave(&head, &id, n)?;
        Ok(Value::Available(head, id, n))
    }

    pub(super) fn vote_wave(&mut self, head: Head, id: &str, n: u8) -> Result<Value> {
        let queue = self.pending_wave(&head, id, n)?;
        let ready = queue.front.take().ok_or(Failure::Stale)?;
        queue.ordinal += 1;
        self.survey = None;
        self.waves.last = Some(ready.path.clone());
        self.accept_wave(ready)
    }

    pub(super) fn switch_wave(&mut self, ready: Ready) {
        let cost = ready.path.staged;
        let p = &mut self.projection;
        p.runs += cost.runs;
        p.positions += cost.positions;
        p.catalog_commits += cost.catalog_commits;
        p.owner_commits += cost.owner_commits;
        p.install_us += cost.install_us;
        p.catalog_us += cost.catalog_us;
        p.owners_us += cost.owners_us;
        p.wait_us += cost.wait_us;
        p.hits += cost.hits;
        p.examined += cost.examined;
        p.peak = p.peak.max(cost.peak);
        p.peak_bytes = p.peak_bytes.max(cost.peak_bytes);
        if self.waves.retired.len() == service::wave::MAX_WINDOWS {
            self.waves.retire();
        }
        let mut next = ready.view;
        next.validation_probes = next
            .validation_probes
            .saturating_add(self.view.validation_probes);
        let old = std::mem::replace(&mut self.view, next);
        self.waves.retired.push(old);
        self.waves.active = ready.binding;
        if !self.waves.batched {
            self.waves.retire();
        }
    }
}
