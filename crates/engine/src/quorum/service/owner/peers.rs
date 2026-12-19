use super::*;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::thread::{self, Builder, Scope, ScopedJoinHandle};

struct Job {
    ticket: Ticket,
    packet: Packet,
}

/// Local independent peers. Cancellation must wait for the operation's real terminal event.
pub struct PollPeers<'s> {
    inboxes: [Option<SyncSender<Job>>; 3],
    outboxes: [Option<Receiver<Completion>>; 3],
    pending: [Option<Ticket>; 3],
    workers: Vec<ScopedJoinHandle<'s, ()>>,
    empty: u16,
    failed: bool,
}

fn abort<'s>(
    inboxes: &mut [Option<SyncSender<Job>>; 3],
    workers: &mut Vec<ScopedJoinHandle<'s, ()>>,
) {
    for inbox in inboxes.iter_mut() {
        *inbox = None;
    }
    for worker in workers.drain(..) {
        let _ = worker.join();
    }
}

impl<'s> PollPeers<'s> {
    pub const STACK_BYTES: usize = 2 * 1024 * 1024;

    pub fn new<'env, N: Network>(scope: &'s Scope<'s, 'env>, inner: &'s N) -> Result<Self> {
        let mut inboxes: [Option<SyncSender<Job>>; 3] = std::array::from_fn(|_| None);
        let mut outboxes: [Option<Receiver<Completion>>; 3] = std::array::from_fn(|_| None);
        let mut workers: Vec<ScopedJoinHandle<'s, ()>> = Vec::with_capacity(3);
        for member in 0..3 {
            let (inbox, inbox_rx) = sync_channel::<Job>(1);
            let (outbox, outbox_rx) = sync_channel::<Completion>(1);
            let (ready, started) = sync_channel::<()>(0);
            let spawned =
                Builder::new()
                    .stack_size(Self::STACK_BYTES)
                    .spawn_scoped(scope, move || {
                        if ready.send(()).is_err() {
                            return;
                        }
                        let mut idle: u16 = 0;
                        loop {
                            match inbox_rx.try_recv() {
                                Ok(Job { ticket, packet }) => {
                                    idle = 0;
                                    let response = inner.send(ticket.member(), &packet);
                                    if outbox.try_send(Completion { ticket, response }).is_err() {
                                        return;
                                    }
                                }
                                Err(TryRecvError::Empty) => {
                                    idle = idle.wrapping_add(1);
                                    if idle == 256 {
                                        idle = 0;
                                        thread::yield_now();
                                    } else {
                                        std::hint::spin_loop();
                                    }
                                }
                                Err(TryRecvError::Disconnected) => return,
                            }
                        }
                    });
            let worker = match spawned {
                Ok(worker) => worker,
                Err(_) => {
                    drop(inbox);
                    abort(&mut inboxes, &mut workers);
                    return Err(Failure::Unavailable);
                }
            };
            workers.push(worker);
            inboxes[member] = Some(inbox);
            outboxes[member] = Some(outbox_rx);
            if started.recv().is_err() {
                abort(&mut inboxes, &mut workers);
                return Err(Failure::Unavailable);
            }
        }
        Ok(Self {
            inboxes,
            outboxes,
            pending: std::array::from_fn(|_| None),
            workers,
            empty: 0,
            failed: false,
        })
    }
}

impl CompletionPort for PollPeers<'_> {
    fn submit(&mut self, ticket: Ticket, packet: Packet) -> Result<()> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        let member = ticket.member();
        if member >= 3 || packet.member != member {
            return Err(Failure::Invalid);
        }
        let slot = member as usize;
        if self.pending[slot].is_some() {
            return Err(Failure::Limit);
        }
        let lane = self.inboxes[slot].as_ref().ok_or(Failure::Unavailable)?;
        match lane.try_send(Job { ticket, packet }) {
            Ok(()) => {
                self.pending[slot] = Some(ticket);
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                self.failed = true;
                Err(Failure::Limit)
            }
            Err(TrySendError::Disconnected(_)) => {
                self.failed = true;
                Err(Failure::Unavailable)
            }
        }
    }

    fn poll(&mut self) -> Result<Option<Completion>> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        for slot in 0..3 {
            let result = match self.outboxes[slot].as_ref() {
                Some(outbox) => outbox.try_recv(),
                None => Err(TryRecvError::Disconnected),
            };
            match result {
                Ok(done) => {
                    if done.ticket.member() as usize != slot
                        || self.pending[slot] != Some(done.ticket)
                    {
                        self.failed = true;
                        return Err(Failure::Stale);
                    }
                    self.pending[slot] = None;
                    self.empty = 0;
                    return Ok(Some(done));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.failed = true;
                    return Err(Failure::Unavailable);
                }
            }
        }
        self.empty = self.empty.wrapping_add(1);
        if self.empty == 256 {
            self.empty = 0;
            thread::yield_now();
        } else {
            std::hint::spin_loop();
        }
        Ok(None)
    }
}

impl Drop for PollPeers<'_> {
    fn drop(&mut self) {
        abort(&mut self.inboxes, &mut self.workers);
    }
}
