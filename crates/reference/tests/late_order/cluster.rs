//! Three in-process voters on independent directories. Not an independent-site claim.

use qoredb::quorum::{
    Boundary, Closure, ClosureState, Config, Leader, Network, Packet, Replica, Response, Snapshot,
};
use qoredb_reference::checked;
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};

pub type Hook = Arc<dyn Fn(Boundary) + Send + Sync>;

pub struct Cluster {
    voters: [Mutex<Option<Replica>>; 3],
    hook: Option<Hook>,
    absent: AtomicU8,
}

impl Cluster {
    /// Open every member that still has its directory, inline and carrying proof.
    pub fn open(
        root: &Path,
        config: Config,
        lost: Option<u8>,
        hook: Option<Hook>,
    ) -> Result<Self, String> {
        let voters = std::array::from_fn(|_| Mutex::new(None));
        let cluster = Self {
            voters,
            hook,
            absent: AtomicU8::new(0),
        };
        for member in 0..3u8 {
            if lost == Some(member) {
                continue;
            }
            let mut replica = checked(Replica::open(
                &root.join(member.to_string()),
                config,
                member,
            ))?;
            checked(replica.use_closure(Closure::Carry))?;
            *cluster.voters[usize::from(member)]
                .lock()
                .map_err(|_| "voter lock poisoned".to_string())? = Some(replica);
        }
        Ok(cluster)
    }

    pub fn elect(&self, config: Config, term: u64) -> Result<Leader<&Self>, String> {
        checked(Leader::elect(config, term, self))
    }

    pub fn snapshots(&self) -> Result<Vec<Snapshot>, String> {
        let mut out = vec![];
        for member in 0..3u8 {
            let mut guard = self.voters[usize::from(member)]
                .lock()
                .map_err(|_| "voter lock poisoned".to_string())?;
            if let Some(replica) = guard.as_mut() {
                out.push(checked(replica.snapshot())?);
            }
        }
        Ok(out)
    }

    pub fn closures(&self) -> Result<Vec<ClosureState>, String> {
        let mut out = vec![];
        for member in 0..3u8 {
            let mut guard = self.voters[usize::from(member)]
                .lock()
                .map_err(|_| "voter lock poisoned".to_string())?;
            if let Some(replica) = guard.as_mut() {
                out.push(checked(replica.closure())?);
            }
        }
        Ok(out)
    }

    pub fn flush(&self) -> Result<(), String> {
        for member in 0..3u8 {
            let mut guard = self.voters[usize::from(member)]
                .lock()
                .map_err(|_| "voter lock poisoned".to_string())?;
            if let Some(replica) = guard.as_mut() {
                checked(replica.flush_projection())?;
            }
        }
        Ok(())
    }

    /// Temporary transport loss. A missing member is never counted as a vote.
    pub fn isolate(&self, mask: u8) {
        self.absent.store(mask, Ordering::Release);
    }

    pub fn present(&self) -> usize {
        (0..3u8)
            .filter(|m| {
                self.voters[usize::from(*m)]
                    .lock()
                    .map(|guard| guard.is_some())
                    .unwrap_or(false)
                    && self.absent.load(Ordering::Acquire) & (1 << m) == 0
            })
            .count()
    }
}

impl Network for &Cluster {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        if self.absent.load(Ordering::Acquire) & (1 << member) != 0 {
            return None;
        }
        let mut guard = self.voters.get(usize::from(member))?.lock().ok()?;
        let replica = guard.as_mut()?;
        Some(replica.handle(packet.clone()))
    }

    fn boundary(&self, phase: Boundary) {
        if let Some(hook) = &self.hook {
            hook(phase);
        }
    }
}
