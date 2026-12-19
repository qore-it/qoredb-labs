//! Prepared transport controls. None of these responses can reach a live leader.
use super::*;
use crate::dispatch_order::cpu;
use qoredb::quorum::{Completion, CompletionPort, Failure, Owner, PollPeers, Resident, Ticket};
use qoredb_goals::order::owner::{self as data, Credits, Path, Sample};
use std::{thread::Scope, time::Duration};

type Transport<T> = std::result::Result<T, Failure>;
const WAIT: Duration = Duration::from_millis(data::WAIT_MS);

pub(in crate::dispatch_order) fn polled<'s, 'env, N: Network>(
    scope: &'s Scope<'s, 'env>,
    net: &'s N,
) -> Result<Owner<'s, N, PollPeers<'s>>> {
    checked(Owner::new(net, checked(PollPeers::new(scope, net))?, WAIT))
}

struct Serial<'a>(&'a Wire);

impl Network for Serial<'_> {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.0.send(id, p)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Transport<Vec<Option<Response>>> {
        Ok(packets
            .iter()
            .enumerate()
            .map(|(i, p)| self.send(i as u8, p))
            .collect())
    }
}

struct Ready<'a> {
    wire: &'a Wire,
    slots: Vec<(Ticket, Packet)>,
}

impl CompletionPort for Ready<'_> {
    fn submit(&mut self, ticket: Ticket, packet: Packet) -> Transport<()> {
        if self.slots.len() == 3 {
            return Err(Failure::Limit);
        }
        self.slots.push((ticket, packet));
        Ok(())
    }

    fn poll(&mut self) -> Transport<Option<Completion>> {
        Ok(self.slots.pop().map(|(ticket, p)| Completion {
            ticket,
            response: self.wire.send(ticket.member(), &p),
        }))
    }
}

fn credits<P: CompletionPort>(n: &Owner<'_, Wire, P>) -> Result<Option<Credits>> {
    let m = checked(n.stats())?;
    if m.fenced
        || m.issued != m.completed
        || m.outstanding != 0
        || m.discarded != 0
        || m.cancelled != 0
    {
        return Err("unpaid endpoint work".into());
    }
    Ok(Some(Credits {
        issued: m.issued,
        completed: m.completed,
        empty_polls: m.empty_polls,
        cancelled: m.cancelled,
        discarded: m.discarded,
        outstanding: m.outstanding,
    }))
}

struct Measurement {
    ready_ns: u64,
    finish_ns: u64,
    rounds: Vec<data::Round>,
    credits: Option<Credits>,
}

fn caller_cpu() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn timed<S: Network>(n: &S, wire: &Wire, rounds: Vec<Round>) -> Result<Measurement> {
    let clock = wire.clock;
    let ready_ns = ns(clock);
    let mut observed = Vec::with_capacity(rounds.len());
    for mut round in rounds {
        let process = cpu();
        let caller = caller_cpu();
        let register_ns = ns(clock);
        wire.install(&mut round)?;
        let copy_ns = ns(clock);
        let packets = round.packets.clone();
        let begin = ns(clock);
        let answer = n.scatter(packets);
        let end = ns(clock);
        let caller_cpu_ns = caller_cpu()
            .checked_sub(caller)
            .ok_or("reversed caller CPU clock")?;
        let cpu_ns = cpu().checked_sub(process).ok_or("reversed CPU clock")?;
        let result = checked(answer)?;
        let jobs = wire.take_jobs(&round.members, begin, end)?;
        let frames_sha256 = verify_frames(&round, &result)?;
        let span = Span {
            begin,
            end,
            count: jobs.len(),
        };
        let probe = Probe {
            span,
            jobs,
            frames_sha256,
            cpu_ns,
        };
        observed.push(data::Round {
            register_ns,
            copy_ns,
            caller_cpu_ns,
            probe,
        });
    }
    Ok(Measurement {
        ready_ns,
        finish_ns: ns(clock),
        rounds: observed,
        credits: None,
    })
}

pub(crate) fn compare(case: data::Case, calls: &[Exchange], spans: &[Span]) -> Result<Sample> {
    let start = cpu();
    let clock = Instant::now();
    let prepared = prepare(calls, spans)?;
    let decode_ns = ns(clock);
    let wire = Wire::new(clock);
    let m = match case.arm {
        Path::Resident => thread::scope(|scope| -> Result<_> {
            let n = checked(Resident::new(scope, &wire))?;
            timed(&n, &wire, prepared)
        })?,
        Path::Polled => thread::scope(|scope| -> Result<_> {
            let n = polled(scope, &wire)?;
            let mut m = timed(&n, &wire, prepared)?;
            m.credits = credits(&n)?;
            Ok(m)
        })?,
        Path::Serial => timed(&Serial(&wire), &wire, prepared)?,
        Path::Ready => {
            let port = Ready {
                wire: &wire,
                slots: Vec::with_capacity(3),
            };
            let n = checked(Owner::new(&wire, port, WAIT))?;
            let mut m = timed(&n, &wire, prepared)?;
            m.credits = credits(&n)?;
            m
        }
    };
    let joined_ns = ns(clock);
    let process_ns = cpu().checked_sub(start).ok_or("reversed process clock")?;
    Ok(Sample {
        case,
        decode_ns,
        ready_ns: m.ready_ns,
        finish_ns: m.finish_ns,
        joined_ns,
        process_ns,
        rounds: m.rounds,
        credits: m.credits,
    })
}
