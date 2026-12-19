//! One admitted fan-out. No queued caller or transferable quorum grant.
use super::*;
use std::sync::{
    Mutex,
    mpsc::{SyncSender, sync_channel},
};
use std::thread::{self, Builder, Scope, ScopedJoinHandle};

const STACK: usize = 2 * 1024 * 1024;

pub(super) fn valid(packets: &[Packet]) -> Result<()> {
    if !(2..=3).contains(&packets.len())
        || packets
            .iter()
            .enumerate()
            .any(|(i, p)| p.member >= 3 || packets[..i].iter().any(|q| q.member == p.member))
    {
        return Err(Failure::Invalid);
    }
    Ok(())
}

pub(super) fn scoped<N: Network + ?Sized>(
    net: &N,
    packets: Vec<Packet>,
) -> Result<Vec<Option<Response>>> {
    valid(&packets)?;
    thread::scope(|scope| {
        let jobs = packets
            .into_iter()
            .map(|p| {
                Builder::new()
                    .stack_size(STACK)
                    .spawn_scoped(scope, move || net.send(p.member, &p))
            })
            .collect::<Vec<_>>();
        let results = jobs
            .into_iter()
            .map(|j| {
                j.map_err(|_| Failure::Unavailable)?
                    .join()
                    .map_err(|_| Failure::Unavailable)
            })
            .collect::<Vec<_>>();
        results.into_iter().collect()
    })
}

struct Job {
    packet: Packet,
    reply: SyncSender<Option<Response>>,
}

/// Three scoped lanes for an internal, trusted peer transport.
/// Closing waits for every admitted send; the transport must bound its own I/O.
pub struct Resident<'s, N: Network> {
    inner: &'s N,
    admission: Mutex<()>,
    lanes: Vec<SyncSender<Job>>,
    workers: Vec<ScopedJoinHandle<'s, ()>>,
}

impl<'s, N: Network> Resident<'s, N> {
    pub const STACK_BYTES: usize = STACK;

    pub fn new<'env>(scope: &'s Scope<'s, 'env>, inner: &'s N) -> Result<Self> {
        let mut pool = Self {
            inner,
            admission: Mutex::new(()),
            lanes: vec![],
            workers: vec![],
        };
        for member in 0..3 {
            let (lane, inbox) = sync_channel::<Job>(1);
            let (ready, started) = sync_channel(0);
            let worker = Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, move || {
                    if ready.send(()).is_err() {
                        return;
                    }
                    while let Ok(job) = inbox.recv() {
                        let response = inner.send(member, &job.packet);
                        if job.reply.send(response).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| Failure::Unavailable)?;
            pool.workers.push(worker);
            pool.lanes.push(lane);
            started.recv().map_err(|_| Failure::Unavailable)?;
        }
        Ok(pool)
    }
}

impl<N: Network> Network for Resident<'_, N> {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let _guard = self.admission.try_lock().ok()?;
        self.inner.send(id, p)
    }

    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        valid(&packets)?;
        let _guard = self
            .admission
            .try_lock()
            .map_err(|_| Failure::Unavailable)?;
        let mut replies = Vec::with_capacity(packets.len());
        let mut lost = false;
        for packet in packets {
            let (reply, rx) = sync_channel(1);
            if self.lanes[packet.member as usize]
                .try_send(Job { packet, reply })
                .is_err()
            {
                lost = true;
                break;
            }
            replies.push(rx);
        }
        let mut results = Vec::with_capacity(replies.len());
        for reply in replies {
            match reply.recv() {
                Ok(value) => results.push(value),
                Err(_) => lost = true,
            }
        }
        if lost {
            Err(Failure::Unavailable)
        } else {
            Ok(results)
        }
    }

    fn boundary(&self, phase: Boundary) {
        self.inner.boundary(phase);
    }
}

impl<N: Network> Drop for Resident<'_, N> {
    fn drop(&mut self) {
        self.lanes.clear();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
