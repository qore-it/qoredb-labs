//! A single owner posts a whole voter round before reaping any completions.
use super::*;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod peers;
pub use peers::PollPeers;

/// Local correlation only. Never a vote, credential, or persistent identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    owner: u64,
    round: u64,
    member: u8,
}

impl Ticket {
    pub fn member(self) -> u8 {
        self.member
    }
}

pub struct Completion {
    pub ticket: Ticket,
    pub response: Option<Response>,
}

/// Nonblocking, trusted transport. Success accepts exactly one job, error accepts none.
/// Each accepted ticket needs one terminal completion, even after a cancellation request.
pub trait CompletionPort: Send {
    fn submit(&mut self, ticket: Ticket, packet: Packet) -> Result<()>;
    fn poll(&mut self) -> Result<Option<Completion>>;
    fn cancel(&mut self, _ticket: Ticket) {}
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OwnerStats {
    pub issued: u64,
    pub completed: u64,
    pub cancelled: u64,
    pub discarded: u64,
    pub empty_polls: u64,
    pub outstanding: u8,
    pub fenced: bool,
}

struct State<P> {
    port: P,
    session: u64,
    round: u64,
    pending: u8,
    stats: OwnerStats,
}

impl<P: CompletionPort> State<P> {
    fn ticket(&self, member: u8) -> Ticket {
        Ticket {
            owner: self.session,
            round: self.round,
            member,
        }
    }

    fn take(&mut self) -> Result<Option<Completion>> {
        if self.stats.fenced {
            return Err(Failure::Unavailable);
        }
        let next = self.port.poll().inspect_err(|_| self.stats.fenced = true)?;
        let Some(item) = next else {
            self.stats.empty_polls = self.stats.empty_polls.saturating_add(1);
            return Ok(None);
        };
        let member = item.ticket.member;
        if member >= 3
            || item.ticket != self.ticket(member)
            || self.pending & (1 << member) == 0
            || item.response.as_ref().is_some_and(|r| r.member != member)
        {
            self.stats.fenced = true;
            return Err(Failure::Corrupt);
        }
        self.pending &= !(1 << member);
        self.stats.completed = self.stats.completed.saturating_add(1);
        Ok(Some(item))
    }

    fn cancel(&mut self) {
        for member in 0..3 {
            if self.pending & (1 << member) != 0 {
                self.port.cancel(self.ticket(member));
                self.stats.cancelled = self.stats.cancelled.saturating_add(1);
            }
        }
    }
}

/// Single data calls remain on `direct`. A failed fan-out can leave work to drain.
pub struct Owner<'a, N: Network, P: CompletionPort> {
    direct: &'a N,
    state: Mutex<State<P>>,
    limit: Duration,
}

impl<'a, N: Network, P: CompletionPort> Owner<'a, N, P> {
    pub fn new(direct: &'a N, port: P, limit: Duration) -> Result<Self> {
        static LAST: Mutex<u64> = Mutex::new(0);
        if limit.is_zero() || limit > Duration::from_secs(120) {
            return Err(Failure::Limit);
        }
        let mut last = LAST.lock().map_err(|_| Failure::Unavailable)?;
        *last = last.checked_add(1).ok_or(Failure::Limit)?;
        Ok(Self {
            direct,
            limit,
            state: Mutex::new(State {
                port,
                session: *last,
                round: 0,
                pending: 0,
                stats: OwnerStats::default(),
            }),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, State<P>>> {
        self.state.try_lock().map_err(|_| Failure::Unavailable)
    }

    fn admit(&self) -> Result<MutexGuard<'_, State<P>>> {
        let guard = self.lock()?;
        if guard.pending != 0 || guard.stats.fenced {
            return Err(Failure::Unavailable);
        }
        Ok(guard)
    }

    pub fn stats(&self) -> Result<OwnerStats> {
        let state = self.lock()?;
        Ok(OwnerStats {
            outstanding: state.pending.count_ones() as u8,
            ..state.stats
        })
    }

    /// Post the cohort; an incomplete submission cancels only the accepted prefix.
    pub fn start(&self, packets: Vec<Packet>) -> Result<Submitted<'_, P>> {
        let deadline = Instant::now() + self.limit;
        resident::valid(&packets)?;
        if packets
            .iter()
            .any(|p| p.config != packets[0].config || p.term != packets[0].term)
        {
            return Err(Failure::Invalid);
        }
        let mut state = self.admit()?;
        state.round = state.round.checked_add(1).ok_or(Failure::Limit)?;
        let mut job = Submitted {
            state,
            deadline,
            order: [0; 3],
            len: packets.len(),
            slots: [None, None, None],
            closed: false,
        };
        for (i, packet) in packets.into_iter().enumerate() {
            let m = packet.member;
            let ticket = job.state.ticket(m);
            job.state.port.submit(ticket, packet)?;
            job.order[i] = m;
            job.state.pending |= 1 << m;
            job.state.stats.issued = job.state.stats.issued.saturating_add(1);
        }
        Ok(job)
    }

    /// Reap late work without returning any of its data. False means still busy.
    pub fn drain(&self) -> Result<bool> {
        let mut s = self.lock()?;
        if s.stats.fenced {
            return Err(Failure::Unavailable);
        }
        while s.pending != 0 {
            if s.take()?.is_none() {
                return Ok(false);
            }
            s.stats.discarded = s.stats.discarded.saturating_add(1);
        }
        Ok(true)
    }
}

/// A dropped round cannot grant its slots to the next caller.
pub struct Submitted<'a, P: CompletionPort> {
    state: MutexGuard<'a, State<P>>,
    deadline: Instant,
    order: [u8; 3],
    len: usize,
    slots: [Option<Response>; 3],
    closed: bool,
}

impl<P: CompletionPort> Submitted<'_, P> {
    #[cfg(test)]
    pub(in crate::quorum) fn expire(&mut self) {
        self.deadline = Instant::now();
    }

    pub fn try_complete(&mut self) -> Result<Option<Vec<Option<Response>>>> {
        if self.closed {
            return Err(Failure::Stale);
        }
        while self.state.pending != 0 {
            if Instant::now() >= self.deadline {
                return Err(Failure::Unavailable);
            }
            let Some(reply) = self.state.take()? else {
                return Ok(None);
            };
            self.slots[reply.ticket.member as usize] = reply.response;
        }
        self.closed = true;
        if Instant::now() >= self.deadline {
            return Err(Failure::Unavailable);
        }
        Ok(Some(
            self.order[..self.len]
                .iter()
                .map(|&m| self.slots[m as usize].take())
                .collect(),
        ))
    }

    /// Signal cancellation and relinquish the caller, not the outstanding tickets.
    pub fn cancel(self) {
        drop(self);
    }
}

impl<P: CompletionPort> Drop for Submitted<'_, P> {
    fn drop(&mut self) {
        if !self.closed {
            self.state.cancel();
        }
    }
}

impl<N: Network, P: CompletionPort> Network for &Owner<'_, N, P> {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        (*self).send(id, p)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        (*self).scatter(packets)
    }
    fn boundary(&self, phase: Boundary) {
        (*self).boundary(phase)
    }
}

impl<N: Network, P: CompletionPort> Network for Owner<'_, N, P> {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        let _claim = self.admit().ok()?;
        self.direct.send(member, packet)
    }

    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        let mut job = self.start(packets)?;
        loop {
            if let Some(results) = job.try_complete()? {
                return Ok(results);
            }
            std::hint::spin_loop();
        }
    }

    fn boundary(&self, phase: Boundary) {
        self.direct.boundary(phase)
    }
}
