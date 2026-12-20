//! Trusted local delivery experiment. A bound offer is not a durable acceptance.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    sync::{Mutex, MutexGuard},
    time::Instant,
};

mod compact;
mod source;
#[cfg(test)]
mod tests;
use source::Source;

pub const BODY_LIMIT: usize = 65_536;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Push,
    Fetch,
}

pub struct Transfer {
    pub session: u64,
    pub sequence: u64,
    pub digest: [u8; 32],
    pub body_sha256: Option<[u8; 32]>,
    pub body_bytes: usize,
    pub copied: u8,
    pub requested: u8,
    pub retired: u8,
    pub before_ns: u64,
    pub after_ns: u64,
}

pub trait Observer: Sync {
    /// A missing request is terminal for this offer, not evidence of failure.
    fn requests(&self, _member: u8, _notice: &[u8; 104]) -> bool {
        true
    }
    /// Log the logical attempt locally. Do not deliver it to the missing peer.
    fn missed(&self, _attempt: &Packet) {}
    fn record(&self, transfer: Transfer);
}

pub struct Courier<'s, 'a, N: Network> {
    net: Resident<'s, N>,
    mode: Mode,
    observer: &'a dyn Observer,
    source: Mutex<Source>,
    addressed: bool,
}

fn elapsed(t: Instant) -> Result<u64> {
    t.elapsed()
        .as_nanos()
        .try_into()
        .map_err(|_| Failure::Limit)
}

impl<'s, 'a, N: Network> Courier<'s, 'a, N> {
    pub fn new(net: Resident<'s, N>, mode: Mode, observer: &'a dyn Observer) -> Result<Self> {
        Ok(Self {
            net,
            mode,
            observer,
            source: Mutex::new(Source::new()?),
            addressed: false,
        })
    }

    pub fn new_addressed(
        net: Resident<'s, N>,
        mode: Mode,
        observer: &'a dyn Observer,
    ) -> Result<Self> {
        if mode != Mode::Push {
            return Err(Failure::Invalid);
        }
        Ok(Self {
            net,
            mode,
            observer,
            source: Mutex::new(Source::new()?),
            addressed: true,
        })
    }

    fn admit(&self) -> Result<MutexGuard<'_, Source>> {
        let state = self.source.try_lock().map_err(|_| Failure::Unavailable)?;
        state.available()?;
        Ok(state)
    }

    fn inspect(&self, source: &mut Source, packet: &Packet) -> Result<Vec<Option<Response>>> {
        let start = Instant::now();
        let mut trace = source.next()?;
        let mut transcript = Sha256::new();
        let mut requests = Vec::with_capacity(3);
        let mut packets = Vec::with_capacity(3);
        for id in 0..3 {
            let request = compact::header(packet, id, trace.session, trace.sequence, 1)?;
            packets.push(compact::inspect(&request)?);
            transcript.update(request);
            requests.push(request);
        }
        trace.before_ns = elapsed(start)?;
        let mut results = self.net.scatter(packets)?;
        let end = Instant::now();
        let mut compact = true;
        for (id, (request, slot)) in requests.iter().zip(&mut results).enumerate() {
            if let Some(response) = slot {
                if let Some(bytes) = compact::reply(request, response)? {
                    transcript.update(bytes);
                    *response = compact::receive(request, &bytes)?;
                } else {
                    // Preserve the complete status for accepted or specialized state.
                    compact = false;
                }
            }
            trace.retired |= 1 << id;
        }
        if compact {
            trace.digest = transcript.finalize().into();
            trace.after_ns = elapsed(end)?;
            self.observer.record(trace);
        }
        Ok(results)
    }

    fn offer(&self, source: &mut Source, packet: &Packet) -> Result<Vec<Option<Response>>> {
        let start = Instant::now();
        let (mut trace, notices) = match packet.call {
            Call::Slices(..) => source.stage_slices(packet)?,
            _ => source.stage(packet)?,
        };
        let mut transcript = Sha256::new();
        let mut packets = Vec::with_capacity(3);
        let mut sent = Vec::with_capacity(3);
        for (id, notice) in notices.iter().enumerate() {
            if id == 0
                && let Call::Slices(head, _) = &packet.call
            {
                let (receipt, local) = source.local(notice, head)?;
                transcript.update(receipt);
                packets.push(local);
                sent.push(id);
                continue;
            }
            let mut request = *notice;
            if self.mode == Mode::Fetch && id != 0 {
                transcript.update(notice);
                if !self.observer.requests(id as u8, notice) {
                    source.retire(notice, false)?;
                    trace.retired |= 1 << id;
                    continue;
                }
                request[4] = 4;
                transcript.update(request);
                trace.requested |= 1 << id;
            }
            let (header, bytes) = source.copy(&request)?;
            transcript.update(header);
            packets.push(source.receive(&header, &bytes)?);
            sent.push(id);
            trace.copied |= 1 << id;
        }
        trace.before_ns = elapsed(start)?;
        for id in 1..3 {
            if trace.retired & (1 << id) != 0 {
                self.observer.missed(&Packet {
                    member: id,
                    ..packet.clone()
                });
            }
        }
        if sent.len() < 2 {
            return Err(Failure::NoQuorum);
        }
        let results = self.net.scatter(packets)?;
        let end = Instant::now();
        let mut slots = vec![None, None, None];
        for (id, reply) in sent.into_iter().zip(results) {
            source.retire(&notices[id], true)?;
            trace.retired |= 1 << id;
            slots[id] = reply;
        }
        source.available()?;
        trace.digest = transcript.finalize().into();
        trace.after_ns = elapsed(end)?;
        self.observer.record(trace);
        Ok(slots)
    }
}

impl<N: Network> Network for Courier<'_, '_, N> {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        let _guard = self.admit().ok()?;
        self.net.send(member, packet)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        let _guard = self.admit()?;
        self.net.scatter(packets)
    }
    fn broadcast(&self, members: &[u8], packet: Packet) -> Result<Vec<Option<Response>>> {
        let mut source = self.admit()?;
        if members == [0, 1, 2] {
            match packet.call {
                Call::Inspect => return self.inspect(&mut source, &packet),
                Call::Offer(_, CutMode::InlineSeal, _) | Call::Slices(..)
                    if self.addressed || matches!(packet.call, Call::Offer(..)) =>
                {
                    let result = self.offer(&mut source, &packet);
                    if result.is_err() {
                        source.abort_completed()?;
                    }
                    return result;
                }
                _ => {}
            }
        }
        self.net.broadcast(members, packet)
    }
    fn boundary(&self, phase: Boundary) {
        self.net.boundary(phase)
    }
}
