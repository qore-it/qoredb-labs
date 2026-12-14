//! Process-local peer transport for exactly the opened members. Not a site.
use crate::Result;
use qoredb::quorum::{
    Boundary, Config, Network, Packet, Projection, Publication, Replica, Response, Snapshot,
};
use qoredb_reference::checked;
use serde::Serialize;
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::Instant,
};

pub type Hook = Arc<dyn Fn(Boundary) + Send + Sync>;

#[derive(Debug, Default, Clone, Serialize)]
pub struct Meter {
    pub calls: u64,
    pub unavailable: u64,
    pub request_bytes: u64,
    pub reply_bytes: u64,
    pub service_ns: [u64; 3],
    pub vote_ns: [u64; 3],
    pub learn_ns: [u64; 3],
}

#[derive(Debug, Serialize)]
pub struct Position {
    pub member: u8,
    pub snapshot: Snapshot,
    pub projection: Projection,
    pub restored_span: u64,
}

#[derive(Debug, Serialize)]
pub struct Flushed {
    pub member: u8,
    pub before: u64,
    pub after: u64,
}

struct State {
    voters: [Mutex<Option<Replica>>; 3],
    available: AtomicU8,
    meter: Mutex<Meter>,
    hook: Option<Hook>,
    captured: Mutex<Option<(u8, Packet)>>,
}

#[derive(Clone)]
pub struct Net(Arc<State>);

impl Network for Net {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        let state = &self.0;
        let i = usize::from(id);
        let mut guard = state.voters.get(i)?.lock().ok()?;
        let allowed = state.available.load(Ordering::Acquire) & (1 << i) != 0;
        let Some(node) = guard.as_mut().filter(|_| allowed) else {
            if let Ok(mut meter) = state.meter.lock() {
                meter.unavailable += 1;
            }
            return None;
        };
        let start = Instant::now();
        let response = node.handle(packet.clone());
        let elapsed = crate::ns(start);
        if packet.is_accept()
            && let Ok(mut captured) = state.captured.lock()
            && captured.is_none()
        {
            *captured = Some((id, packet.clone()));
        }
        drop(guard);
        let request = serde_json::to_vec(packet).ok()?.len() as u64;
        let reply = serde_json::to_vec(&response).ok()?.len() as u64;
        let mut meter = state.meter.lock().ok()?;
        meter.calls += 1;
        meter.request_bytes += request + 4;
        meter.reply_bytes += reply + 4;
        meter.service_ns[i] += elapsed;
        if packet.is_accept() {
            meter.vote_ns[i] += elapsed;
        }
        if packet.is_learning() {
            meter.learn_ns[i] += elapsed;
        }
        Some(response)
    }

    fn boundary(&self, phase: Boundary) {
        if let Some(hook) = &self.0.hook {
            hook(phase);
        }
    }
}

impl Net {
    pub fn open(
        root: &Path,
        config: Config,
        ids: &[u8],
        mode: Publication,
        hook: Option<Hook>,
    ) -> Result<Self> {
        let voters = std::array::from_fn(|_| Mutex::new(None));
        let mut mask = 0u8;
        for &id in ids {
            if id > 2 {
                return Err("invalid voter identity".into());
            }
            mask |= 1 << id;
            let mut node = checked(Replica::open(&root.join(id.to_string()), config, id))?;
            checked(node.use_publication(mode))?;
            *voters[usize::from(id)]
                .lock()
                .map_err(|_| "voter lock poisoned")? = Some(node);
        }
        if mask == 0 {
            return Err("no member was opened".into());
        }
        Ok(Self(Arc::new(State {
            voters,
            available: AtomicU8::new(mask),
            meter: Mutex::default(),
            hook,
            captured: Mutex::default(),
        })))
    }

    pub fn mask(&self) -> u8 {
        self.0.available.load(Ordering::Acquire)
    }

    pub fn set_available(&self, mask: u8) {
        self.0.available.store(mask, Ordering::Release);
    }

    pub fn positions(&self) -> Result<Vec<Position>> {
        let mut all = vec![];
        for id in 0..3u8 {
            let guard = self.0.voters[usize::from(id)]
                .lock()
                .map_err(|_| "voter lock poisoned")?;
            if let Some(replica) = guard.as_ref() {
                all.push(Position {
                    member: id,
                    snapshot: checked(replica.snapshot())?,
                    projection: checked(replica.projection())?,
                    restored_span: replica.restored_span(),
                });
            }
        }
        Ok(all)
    }

    pub fn flush(&self) -> Result<Vec<Flushed>> {
        let mut all = vec![];
        for id in 0..3u8 {
            let mut guard = self.0.voters[usize::from(id)]
                .lock()
                .map_err(|_| "voter lock poisoned")?;
            if let Some(replica) = guard.as_mut() {
                let before = checked(replica.projection())?.debt;
                checked(replica.flush_projection())?;
                let after = checked(replica.projection())?.debt;
                all.push(Flushed {
                    member: id,
                    before,
                    after,
                });
            }
        }
        Ok(all)
    }

    pub fn captured(&self) -> Option<(u8, Packet)> {
        self.0.captured.lock().ok().and_then(|slot| (*slot).clone())
    }

    pub fn meter(&self) -> Meter {
        self.0
            .meter
            .lock()
            .map(|m| (*m).clone())
            .unwrap_or_default()
    }

    pub fn close(&self) {
        for id in 0..3u8 {
            if let Ok(mut guard) = self.0.voters[usize::from(id)].lock()
                && let Some(replica) = guard.take()
            {
                drop(replica);
            }
        }
    }
}
