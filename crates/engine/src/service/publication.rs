//! Opportunistic grouping for unconditional main commits only.
use crate::{CommitRequest, CommitTiming, Error, Receipt, Result, Store};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, SyncSender},
};
use std::thread::{self, JoinHandle};

mod serial;
use serial::Admission;
#[cfg(test)]
mod tests;

/// Completed `commit` requests since startup. Excludes guarded writes, branch
/// traffic, checkpoints, and maintenance. Not persisted or used for recovery.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitStats {
    pub group_size: usize,
    pub requests: u64,
    pub positions: u64,
    pub durable_commits: u64,
    pub shared_commits: u64,
    pub shared_positions: u64,
    pub replays: u64,
    pub rejected: u64,
    pub failed: u64,
    pub largest_group: usize,
    pub isolated_batches: u64,
}

impl CommitStats {
    fn published(&mut self, width: usize) {
        self.positions += width as u64;
        self.durable_commits += 1;
        self.largest_group = self.largest_group.max(width);
        if width > 1 {
            self.shared_commits += 1;
            self.shared_positions += width as u64;
        }
    }

    fn scalar(&mut self, store: &mut Store, request: &CommitRequest) -> Result<Receipt> {
        let mut timing = CommitTiming::default();
        let result = store.commit_with_timing(request, &mut timing);
        self.requests += 1;
        match &result {
            Ok(_) if timing.durable_commit.is_some() => self.published(1),
            Ok(_) => self.replays += 1,
            Err(
                Error::Invalid(_)
                | Error::Limit(_)
                | Error::RequestConflict
                | Error::Unsupported(_),
            ) => self.rejected += 1,
            Err(_) => self.failed += 1,
        }
        result
    }

    fn publish(
        &mut self,
        store: &mut Store,
        requests: &mut Vec<CommitRequest>,
        ready: impl Iterator<Item = CommitRequest>,
    ) -> Vec<Result<Receipt>> {
        let room = self.group_size - requests.len();
        match store.publish_group(requests, ready.take(room)) {
            Ok(base) => {
                self.requests += requests.len() as u64;
                self.published(requests.len());
                return requests
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        Ok(Receipt {
                            store_id: base.store_id,
                            sequence: base.sequence + i as u64 + 1,
                            events: row.mutations.len() as u16,
                        })
                    })
                    .collect();
            }
            // Shape, duplicate ID or state-dependent refusal before publication.
            Err(Error::Invalid(_) | Error::Limit(_)) => {
                self.isolated_batches += u64::from(requests.len() > 1)
            }
            Err(error) => {
                self.requests += requests.len() as u64;
                self.failed += requests.len() as u64;
                return failures(error, requests.len());
            }
        }
        requests.iter().map(|r| self.scalar(store, r)).collect()
    }
}

fn failures(error: Error, n: usize) -> Vec<Result<Receipt>> {
    let rest = (1..n)
        .map(|_| {
            Err(match &error {
                Error::OutcomeUnknown(message) => Error::OutcomeUnknown(message.clone()),
                _ => Error::NeedsRecovery,
            })
        })
        .collect::<Vec<_>>();
    std::iter::once(Err(error)).chain(rest).collect()
}

type Writer = Arc<Mutex<Store>>;
type Counters = Arc<Mutex<CommitStats>>;
type Job = (CommitRequest, SyncSender<Result<Receipt>>);

pub(super) struct Publisher {
    stats: Counters,
    queue: Option<SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    admission: Option<Arc<Admission>>,
}

impl Publisher {
    pub fn new(writer: &Writer, group_size: usize, serial: bool) -> std::io::Result<Self> {
        let stats = Arc::new(Mutex::new(CommitStats {
            group_size,
            ..Default::default()
        }));
        if group_size == 1 {
            return Ok(Self {
                stats,
                queue: None,
                worker: None,
                admission: None,
            });
        }
        let (queue, rx) = mpsc::sync_channel(group_size);
        let db = writer.clone();
        let metrics = stats.clone();
        let admission = serial.then(|| Arc::new(Admission::default()));
        let order = admission.clone();
        let worker = thread::Builder::new()
            .name("qoredb-publish".into())
            .spawn(move || {
                drain(rx, &db, &metrics, group_size, order.as_deref());
            })?;
        Ok(Self {
            stats,
            queue: Some(queue),
            worker: Some(worker),
            admission,
        })
    }

    pub fn serial_read<'a>(&self, writer: &'a Writer) -> Result<std::sync::MutexGuard<'a, Store>> {
        serial::acquire(self.admission.as_deref(), writer)
    }

    pub fn submit(&self, writer: &Writer, request: CommitRequest) -> Result<Receipt> {
        if let Some(queue) = &self.queue {
            let (reply, wait) = mpsc::sync_channel(1);
            queue
                .send((request, reply))
                .map_err(|_| Error::NeedsRecovery)?;
            return wait
                .recv()
                .map_err(|_| Error::OutcomeUnknown("publisher disconnected".into()))?;
        }
        let mut store = writer.lock().map_err(|_| Error::NeedsRecovery)?;
        let mut stats = self.stats.lock().map_err(|_| Error::NeedsRecovery)?;
        stats.scalar(&mut store, &request)
    }

    pub fn stats(&self) -> Result<CommitStats> {
        self.stats
            .lock()
            .map(|s| *s)
            .map_err(|_| Error::NeedsRecovery)
    }

    pub fn failed(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        drop(self.queue.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn drain(
    rx: Receiver<Job>,
    writer: &Writer,
    stats: &Counters,
    width: usize,
    order: Option<&Admission>,
) {
    while let Ok(first) = rx.recv() {
        let Ok(mut store) = serial::acquire(order, writer) else {
            break;
        };
        // Never wait for another request once the writer is available.
        let (mut requests, mut replies): (Vec<_>, Vec<_>) = std::iter::once(first)
            .chain(rx.try_iter().take(width - 1))
            .unzip();
        let Ok(mut counters) = stats.lock() else {
            break;
        };
        let ready = rx.try_iter().map(|(row, reply)| {
            replies.push(reply);
            row
        });
        let results = counters.publish(&mut store, &mut requests, ready);
        drop(counters);
        drop(store);
        for (response, result) in replies.into_iter().zip(results) {
            let _ = response.send(result);
        }
    }
}
