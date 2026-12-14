//! Trusted local transport. Independent directories, not independent sites.
use crate::{Result, checked};
mod audit;
mod barrier;
pub use audit::{Audit, Sample};
pub use barrier::Install;
use qoredb::quorum::{
    Boundary, Config, Design, Head, Leader, Network, Packet, Projection, Publication,
    PublicationWork, Replica, Response, Snapshot,
    live::{self, Capacity, Learner, Window},
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU8, Ordering},
    },
    time::Instant,
};

pub type Service = Leader<Peers>;
type Callback = Arc<dyn Fn(Boundary) + Send + Sync>;

#[derive(Debug, Default, Clone, Serialize)]
pub struct Traffic {
    pub calls: u64,
    pub unavailable: u64,
    pub request_bytes: u64,
    pub reply_bytes: u64,
    pub service_ns: [u64; 3],
    pub accept_ns: [u64; 3],
    pub learn_ns: [u64; 3],
    pub queue_ns: [u64; 3],
}

#[derive(Debug, Serialize)]
pub struct Voter {
    pub snapshot: Snapshot,
    pub publication: Projection,
}

struct State {
    voters: [Mutex<Option<Replica>>; 3],
    counters: Mutex<Traffic>,
    mask: AtomicU8,
    callback: Option<Callback>,
}

#[derive(Clone)]
pub struct Peers(Arc<State>);

fn elapsed(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

impl Network for Peers {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        let i = usize::from(id);
        let t = Instant::now();
        let mut role = self.0.voters.get(i)?.lock().ok()?;
        let delay = elapsed(t);
        let Some(node) = role
            .as_mut()
            .filter(|_| self.0.mask.load(Ordering::Acquire) & (1 << i) == 0)
        else {
            self.0.counters.lock().ok()?.unavailable += 1;
            return None;
        };
        let start = Instant::now();
        let response = node.handle(packet.clone());
        let time = elapsed(start);
        drop(role);
        let request = serde_json::to_vec(packet).ok()?.len() as u64;
        let reply = serde_json::to_vec(&response).ok()?.len() as u64;
        let mut m = self.0.counters.lock().ok()?;
        m.calls += 1;
        m.request_bytes += request + 4;
        m.reply_bytes += reply + 4;
        m.service_ns[i] += time;
        m.queue_ns[i] += delay;
        if packet.is_accept() {
            m.accept_ns[i] += time;
        }
        if packet.is_learning() {
            m.learn_ns[i] += time;
        }
        Some(response)
    }
    fn boundary(&self, phase: Boundary) {
        if let Some(callback) = &self.0.callback {
            callback(phase);
        }
    }
}

pub struct Local {
    root: PathBuf,
    config: Config,
    peers: Peers,
    service: Service,
}

fn member(root: &Path, config: Config, id: usize) -> PathBuf {
    if config.generation == 2 && id == 0 {
        root.join("learner")
    } else {
        root.join(id.to_string())
    }
}

impl Local {
    pub fn create(root: &Path, placement: [u8; 3]) -> Result<Self> {
        let config = checked(live::bootstrap(root, placement))?;
        Self::open(root, config, 1)
    }
    pub fn open(root: &Path, config: Config, term: u64) -> Result<Self> {
        Self::with_boundary(root, config, term, None)
    }
    pub fn with_boundary(
        root: &Path,
        config: Config,
        term: u64,
        callback: Option<Callback>,
    ) -> Result<Self> {
        if config.design != Design::Complete || !(1..=2).contains(&config.generation) {
            return Err("unsupported local membership".into());
        }
        let voters = std::array::from_fn(|_| Mutex::new(None));
        for (id, slot) in voters.iter().enumerate() {
            let dir = member(root, config, id);
            let mut replica = checked(Replica::open(&dir, config, id as u8))?;
            checked(replica.use_publication(Publication::Grouped))?;
            *slot.lock().map_err(|_| "voter lock")? = Some(replica);
        }
        let peers = Peers(Arc::new(State {
            voters,
            callback,
            mask: AtomicU8::new(0),
            counters: Mutex::default(),
        }));
        let service = checked(Leader::elect(config, term, peers.clone()))?;
        Ok(Self {
            root: root.into(),
            config,
            peers,
            service,
        })
    }
    pub fn config(&self) -> Config {
        self.config
    }
    pub fn service(&self) -> &Service {
        &self.service
    }
    pub fn service_mut(&mut self) -> &mut Service {
        &mut self.service
    }
    /// Return the superseded session so a caller can establish it has been fenced.
    pub fn renew(&mut self, term: u64) -> Result<Service> {
        let leader = checked(Leader::elect(self.config, term, self.peers.clone()))?;
        if leader.head() != self.head() {
            return Err("unexpected outcome at term barrier".into());
        }
        Ok(std::mem::replace(&mut self.service, leader))
    }
    pub fn head(&self) -> &Head {
        self.service.head()
    }
    pub fn traffic(&self) -> Result<Traffic> {
        self.peers
            .0
            .counters
            .lock()
            .map(|m| m.clone())
            .map_err(|_| "transport meter poisoned".into())
    }
    pub fn voters(&self) -> Result<Vec<Voter>> {
        let mut all = vec![];
        for id in 0..3 {
            let guard = self.peers.lock(id)?;
            if let Some(r) = guard.as_ref() {
                let snapshot = checked(r.snapshot())?;
                let publication = checked(r.projection())?;
                if &snapshot.head != self.head()
                    || publication.head != snapshot.head
                    || snapshot.pending.is_some()
                    || publication.debt != 0
                    || publication.durable != snapshot.head.slot
                {
                    return Err("voter is not at the common durable cut".into());
                }
                all.push(Voter {
                    snapshot,
                    publication,
                });
            }
        }
        if all.len() < 2 {
            return Err("missing majority".into());
        }
        Ok(all)
    }
    /// Temporary transport loss. Do not copy or count the missing member as a vote.
    pub fn isolate(&self, mask: u8) -> Result<()> {
        if mask > 7 {
            return Err("invalid voter mask".into());
        }
        self.peers.0.mask.store(mask, Ordering::Release);
        Ok(())
    }
    /// Close the retiring member before its directory is removed by the operator.
    pub fn detach(&mut self) -> Result<Repair> {
        if self.config.generation != 1 || self.peers.0.mask.load(Ordering::Acquire) != 0 {
            return Err("cannot detach in this membership".into());
        }
        let learner = checked(Learner::open(&self.root.join("learner"), self.config))?;
        let old = self.peers.lock(0)?.take().ok_or("already detached")?;
        drop(old);
        Ok(Repair {
            peers: self.peers.clone(),
            learner,
            history: Vec::new(),
            grouped: false,
        })
    }
    /// No further use of the old leader is allowed if the barrier fails.
    pub fn promote(self, repair: Repair) -> Result<Self> {
        if !Arc::ptr_eq(&self.peers.0, &repair.peers.0)
            || self
                .root
                .join("0")
                .try_exists()
                .map_err(|e| e.to_string())?
            || repair.head()? != *self.head()
            || self.peers.0.mask.load(Ordering::Acquire) != 0
        {
            return Err("replacement has not caught up or the old member is not retired".into());
        }
        let old = self.head().clone();
        let (config, mut replacement) = {
            let mut a = self.peers.lock(1)?;
            let mut b = self.peers.lock(2)?;
            checked(live::promote(
                [a.as_mut().ok_or("donor 1")?, b.as_mut().ok_or("donor 2")?],
                repair.learner,
            ))?
        };
        checked(replacement.use_publication(Publication::Grouped))?;
        *self.peers.lock(0)? = Some(replacement);
        let service = checked(Leader::elect(config, 1, self.peers.clone()))?;
        if service.head() != &old || config.domain != self.config.domain || config.generation != 2 {
            return Err("promotion changed authority".into());
        }
        Ok(Self {
            config,
            service,
            ..self
        })
    }
}

impl Peers {
    fn lock(&self, id: usize) -> Result<MutexGuard<'_, Option<Replica>>> {
        self.0.voters[id]
            .lock()
            .map_err(|_| "replica lock poisoned".into())
    }
}

pub struct Repair {
    peers: Peers,
    learner: Learner,
    history: Vec<WindowCost>,
    grouped: bool,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct WindowCost {
    pub before: u64,
    pub through: Head,
    pub bytes: u64,
    pub donor_ns: u64,
    pub install_ns: u64,
    pub elapsed_ns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<PublicationWork>,
}

impl Repair {
    pub fn group_installs(&mut self) {
        self.grouped = true;
    }
    pub fn head(&self) -> Result<Head> {
        Ok(checked(self.learner.snapshot())?.head)
    }
    pub fn history(&self) -> &[WindowCost] {
        &self.history
    }
    pub fn step(&mut self, through: u64) -> Result<bool> {
        let start = Instant::now();
        let capacity = Capacity {
            available_bytes: 4 * 1048576,
            incoming_bytes: 2 * 1048576,
            installs: 4,
            arrivals: 2,
        };
        let base = checked(self.learner.base())?;
        let before = base.head.slot;
        if before > through {
            return Err("backwards repair target".into());
        }
        if before == through {
            return Ok(false);
        }
        let window = if let Some(pending) = checked(self.learner.pending_window())? {
            if pending.through().slot > through {
                return Err("target inside a pending install".into());
            }
            pending.clone()
        } else {
            let a = self.peers.lock(1)?;
            let b = self.peers.lock(2)?;
            checked(Window::prefix(
                [a.as_ref().ok_or("donor 1")?, b.as_ref().ok_or("donor 2")?],
                base,
                0,
                capacity,
                through,
            ))?
            .ok_or("target above common prefix")?
        };
        checked(self.learner.begin(&window))?;
        let donor = Instant::now();
        let mut bytes = serde_json::to_vec(&window)
            .map_err(|e| e.to_string())?
            .len() as u64;
        let mut pieces = vec![];
        for position in before + 1..=window.through().slot {
            let p = checked(
                self.peers
                    .lock(1)?
                    .as_mut()
                    .ok_or("donor 1")?
                    .export(&window, position, false),
            )?;
            bytes += checked(p.bytes())? as u64;
            pieces.push(p);
        }
        let donor_ns = elapsed(donor);
        let install = Instant::now();
        let (next, publication) = if self.grouped {
            let (next, work) = checked(self.learner.install_grouped(&pieces))?;
            (next, Some(work))
        } else {
            (checked(self.learner.install_run(&pieces))?, None)
        };
        let install_ns = elapsed(install);
        if next != *window.through() || next.slot <= before || next.slot - before > 4 {
            return Err("window did not close".into());
        }
        self.history.push(WindowCost {
            before,
            through: next,
            bytes,
            donor_ns,
            install_ns,
            elapsed_ns: elapsed(start),
            publication,
        });
        Ok(true)
    }
    pub fn catch_up(&mut self, through: u64) -> Result<()> {
        while self.step(through)? {}
        Ok(())
    }
}
