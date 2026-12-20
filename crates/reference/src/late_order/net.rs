use super::*;
use qoredb::quorum::{Closure, Network, Packet, Publication, Replica, Response, Snapshot};
use qoredb_goals::order::address::Timing;
use qoredb_goals::order::{Exchange, Meter, VoteTimes};
use std::sync::Mutex;

pub(crate) struct Link {
    pub clock: Instant,
    pub nodes: [Mutex<Replica>; 2],
    calls: Mutex<Vec<Exchange>>,
    reads: Option<Mutex<Vec<Timing>>>,
    study: Study,
    pub waves: Mutex<Vec<order::wave::Copy>>,
}

impl Network for &Link {
    fn send(&self, id: u8, message: &Packet) -> Option<Response> {
        let start_ns = ns(self.clock);
        if let Some(reads) = &self.reads
            && message.is_read()
        {
            return self.read(id, message, start_ns, reads);
        }
        let mut vote = None;
        let mut probing = None;
        let mut cut = None;
        let response = self.nodes.get(usize::from(id)).map(|n| {
            let mut voter = n.lock().expect("test voter");
            let before = voter.validation_probes();
            let response = voter.handle(message.clone());
            if let Some(path) = voter.last_wave() {
                self.waves
                    .lock()
                    .expect("wave meter")
                    .push(crate::wave_order::observe(self.clock, id, path, false));
            }
            if self.study == Study::Cut {
                cut = Some(json!(voter.cut_work()));
            }
            if matches!(self.study, Study::Incremental | Study::Cut) {
                probing = Some(
                    json!({"probes":voter.validation_probes()-before,"check":voter.last_check()}),
                );
            }
            if self.study != Study::Late
                && let Some(t) = voter.last_vote()
            {
                let at = |i: Instant| i.duration_since(self.clock).as_nanos() as u64;
                let interval = |(a, b)| [at(a), at(b)];
                vote = Some(VoteTimes {
                    validation: interval(t.validation),
                    prepared: at(t.prepared),
                    ledger: interval(t.ledger),
                    draft: t.draft.map(interval),
                });
            }
            response
        });
        let request = serde_json::to_string(message).expect("serializable packet");
        let reply = response
            .as_ref()
            .map(|v| serde_json::to_string(v).expect("serializable reply"));
        self.calls.lock().expect("test transport").push(Exchange {
            start_ns,
            finish_ns: ns(self.clock),
            request,
            response: reply,
            vote,
            probing,
            cut,
        });
        response
    }
}

pub(crate) struct Before {
    snapshot: Snapshot,
    ledger: u64,
}

impl Link {
    pub fn open(dir: &Path, config: Config, carry: bool, study: Study) -> Result<Self> {
        let voter = |id: u8| -> Result<Mutex<Replica>> {
            let mut node = checked(Replica::open(&dir.join(id.to_string()), config, id))?;
            if carry {
                checked(node.use_closure(Closure::Carry))?;
            } else {
                checked(node.use_publication(Publication::Suffix))?;
            }
            Ok(Mutex::new(node))
        };
        Ok(Self {
            nodes: [voter(0)?, voter(1)?],
            calls: Mutex::default(),
            reads: None,
            waves: Mutex::default(),
            clock: Instant::now(),
            study,
        })
    }

    pub(crate) fn measure_reads(&mut self) {
        self.reads = Some(Mutex::new(Vec::new()));
    }

    pub(crate) fn read_times(&self, start: u64, end: u64) -> Result<Vec<Timing>> {
        let mut log = self
            .reads
            .as_ref()
            .ok_or("disabled read clock")?
            .lock()
            .map_err(|_| "read clock")?;
        Ok(log
            .drain(..)
            .filter(|r| r.start >= start && r.finish <= end)
            .collect())
    }

    fn read(
        &self,
        id: u8,
        message: &Packet,
        start: u64,
        reads: &Mutex<Vec<Timing>>,
    ) -> Option<Response> {
        let request = serde_json::to_string(message).ok()?;
        let sent = ns(self.clock);
        let packet = serde_json::from_str(&request).ok()?;
        let received = ns(self.clock);
        let mut voter = self.nodes.get(usize::from(id))?.lock().ok()?;
        let before = voter.validation_probes();
        let (raw, selected) = voter.read_wire(packet).ok()?;
        let encoded = ns(self.clock);
        let response = serde_json::from_str(&raw).ok()?;
        let consumed = ns(self.clock);
        let probing =
            Some(json!({"probes":voter.validation_probes()-before,"check":voter.last_check()}));
        let cut = Some(json!(voter.cut_work()));
        drop(voter);
        let selected = selected.duration_since(self.clock).as_nanos() as u64;
        let request_sha256 = crate::sha(request.as_bytes());
        let response_sha256 = crate::sha(raw.as_bytes());
        let mut calls = self.calls.lock().ok()?;
        let mut timings = reads.lock().ok()?;
        let finish = ns(self.clock);
        calls.push(Exchange {
            start_ns: start,
            finish_ns: finish,
            request,
            response: Some(raw),
            vote: None,
            probing,
            cut,
        });
        timings.push(Timing {
            start,
            sent,
            received,
            selected,
            encoded,
            consumed,
            finish,
            request_sha256,
            response_sha256,
        });
        Some(response)
    }

    pub fn drain(&self) -> Result<()> {
        let flush = |i: usize| {
            checked(
                self.nodes[i]
                    .lock()
                    .map_err(|_| "voter")?
                    .flush_projection(),
            )
        };
        thread::scope(|s| {
            let other = s.spawn(|| flush(1));
            flush(0)?;
            other.join().map_err(|_| "flush failed")?
        })
    }

    pub fn take(&self) -> Result<Vec<Exchange>> {
        let mut wire = std::mem::take(&mut *self.calls.lock().map_err(|_| "meter")?);
        wire.sort_by_key(|e| e.start_ns);
        Ok(wire)
    }

    pub fn baseline(&self) -> Result<[Before; 2]> {
        let read = |i: usize| -> Result<Before> {
            let node = self.nodes[i].lock().map_err(|_| "voter")?;
            Ok(Before {
                ledger: checked(node.ledger_cut())?.sequence,
                snapshot: checked(node.snapshot())?,
            })
        };
        Ok([read(0)?, read(1)?])
    }

    pub fn measure_frames(
        &self,
        start: &[Before; 2],
        growth: &mut [[u64; 3]; 2],
        phase: usize,
    ) -> Result<()> {
        if self.study != Study::Cut {
            return Ok(());
        }
        for (i, phases) in growth.iter_mut().enumerate() {
            let node = self.nodes[i].lock().map_err(|_| "voter")?;
            let earlier = start[i].snapshot.ledger + phases[..phase].iter().sum::<u64>();
            phases[phase] = checked(node.ledger_frame_bytes())?
                .checked_sub(earlier)
                .ok_or("ledger reset")?;
        }
        Ok(())
    }

    pub fn at_ack(
        &self,
        carry: bool,
        baseline: &[Before; 2],
        expected: &Head,
    ) -> Result<[Meter; 2]> {
        let read = |i: usize| -> Result<Meter> {
            let node = self.nodes[i].lock().map_err(|_| "voter")?;
            let state = checked(node.projection())?;
            let c = if carry {
                checked(node.closure())?.debt
            } else {
                0
            };
            let io = node.intent_io();
            if state.head != *expected || checked(node.snapshot())?.pending.is_some() {
                return Err("missing applied head".into());
            }
            Ok(Meter {
                member: i as u8,
                ledger_start: baseline[i].ledger,
                ledger_ack: checked(node.ledger_cut())?.sequence,
                ledger_end: 0,
                ledger_bytes: 0,
                ledger_growth: 0,
                projection_growth: 0,
                ack_debt: state.debt,
                end_debt: 0,
                carried: c,
                installed: state.durable,
                writes: io.writes,
                written_bytes: io.written_bytes,
                reads: io.reads,
                read_bytes: io.read_bytes,
                frame_growth: None,
            })
        };
        Ok([read(0)?, read(1)?])
    }

    pub fn finish(
        &self,
        meters: &mut [Meter; 2],
        start: &[Before; 2],
        expected: &Head,
    ) -> Result<()> {
        for (i, meter) in meters.iter_mut().enumerate() {
            let node = self.nodes[i].lock().map_err(|_| "voter")?;
            let projection = checked(node.projection())?;
            let after = checked(node.snapshot())?;
            if projection.head != *expected
                || projection.durable != expected.slot
                || after.pending.is_some()
            {
                return Err("unclosed voter".into());
            }
            let prev = &start[i].snapshot;
            meter.end_debt = projection.debt;
            meter.ledger_end = checked(node.ledger_cut())?.sequence;
            meter.ledger_growth = after
                .ledger
                .checked_sub(prev.ledger)
                .ok_or("ledger shrank")?;
            meter.projection_growth = after
                .projection
                .checked_sub(prev.projection)
                .ok_or("view shrank")?;
            meter.ledger_bytes = after
                .work
                .ledger_bytes
                .checked_sub(prev.work.ledger_bytes)
                .ok_or("ledger counter reset")?;
        }
        Ok(())
    }
}
