use super::super::{BAD, ensure, issue};
use super::{Arm, Gate, LIMIT, Overlay, Pair, Phases, Tip};
use crate::{Cut, Error, Result, Store};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_millis(16);

pub(super) struct Offers {
    pub count: u64,
    pub start: Option<mpsc::Sender<Instant>>,
}

struct Sample {
    due: Instant,
    issued: Instant,
    replied: Instant,
    phase: Phases,
}

pub(super) struct Trace {
    calls: Vec<Sample>,
    applied: Vec<(Instant, Duration)>,
    peak: u64,
    arm: Arm,
}

fn p99(mut times: Vec<Duration>) -> u128 {
    times.sort_unstable();
    times[(times.len() * 99).div_ceil(100) - 1].as_micros()
}

impl Trace {
    pub fn window(&self) -> (Instant, Instant) {
        let begin = self.calls[0].due;
        (begin, begin + PERIOD * self.calls.len() as u32)
    }

    pub fn queued(&self, offers: usize) -> (usize, usize) {
        let at = self.calls[0].due + PERIOD * offers as u32;
        let calls = &self.calls[..offers];
        let issued = calls.partition_point(|c| c.issued <= at);
        let replied = calls.partition_point(|c| c.replied <= at);
        (offers - issued, offers - replied)
    }

    pub fn report(&self, began: Instant, finished: Instant) -> Value {
        let count = self.calls.len();
        let (start, deadline) = self.window();
        let issued = self.calls.iter().filter(|x| x.issued <= deadline).count();
        let replied = self.calls.iter().filter(|x| x.replied <= deadline).count();
        let applied = self.applied.iter().filter(|(t, _)| *t <= deadline).count();
        let overlap = self
            .calls
            .iter()
            .filter(|x| x.replied >= began && x.replied < finished)
            .count();
        let service = self
            .calls
            .iter()
            .map(|x| x.replied - x.issued)
            .sum::<Duration>();
        let total = |part: fn(Phases) -> Duration| {
            self.calls.iter().map(|x| part(x.phase)).sum::<Duration>()
        };
        let source = total(|p| p.ordinary);
        let capture = total(|p| p.capture);
        let publication = total(|p| p.publish);
        let residual = service - source - capture - publication;
        assert!(total(|p| p.file + p.directory + p.check) <= publication);
        let file_calls = self.calls.iter().map(|x| x.phase.file_calls).sum::<u64>();
        let dir_calls = self.calls.iter().map(|x| x.phase.dir_calls).sum::<u64>();
        let span = self.calls.last().unwrap().replied - start;
        let service_ok = replied == count
            && issued == count
            && overlap > 8
            && (self.arm == Arm::Ordinary || applied == count - 2);
        let tails = |time: fn(&Sample) -> Duration| p99(self.calls.iter().map(time).collect());
        json!({
            "offers":count,"issued":issued,"replies":replied,"applied":applied,
            "not_issued":count-issued,"in_flight":issued-replied,"late":count-replied,
            "applied_late":self.applied.len()-applied,"peak_debt_bound":self.peak,
            "during_transfer":overlap,"transfer_us":(finished-began).as_micros(),"window_met":service_ok,
            "span_us":span.as_micros(),"scheduled_p99_us":tails(|c|c.replied-c.due),
            "issued_p99_us":tails(|c|c.replied-c.issued),"max_start_delay_us":self.calls.iter().map(|c|(c.issued-c.due).as_micros()).max(),
            "service_us":service.as_micros(),"ordinary_us":source.as_micros(),
            "capture_encode_us":capture.as_micros(),"publish_us":publication.as_micros(),
            "residual_us":residual.as_micros(),"file_sync_us":total(|p|p.file).as_micros(),
            "dir_sync_us":total(|p|p.directory).as_micros(),"readback_us":total(|p|p.check).as_micros(),
            "file_syncs":file_calls,"dir_syncs":dir_calls,
            "apply_us":self.applied.iter().map(|(_,d)|*d).sum::<Duration>().as_micros(),
            "folds":self.applied.len()
        })
    }
}

impl Arm {
    pub fn run(
        self,
        db: &mut Store,
        old: Cut,
        offers: Offers,
        gate: &mut Gate,
        root: &Path,
        pair: Option<&Pair>,
    ) -> Result<Trace> {
        let count = offers.count;
        let mut index = if self == Self::Ordinary {
            None
        } else {
            Some(Overlay::new(root, gate.tip.clone())?)
        };
        let counter = AtomicU64::new(0);
        let queue = gate.queue.clone();
        thread::scope(|scope| {
            let (sender, rx) = mpsc::sync_channel::<Tip>(LIMIT as usize);
            let progress = &counter;
            let worker = scope.spawn(move || -> Result<Vec<(Instant, Duration)>> {
                let mut applied = Vec::new();
                for tip in rx {
                    let start = Instant::now();
                    let overlay = index.as_mut().ok_or(BAD)?;
                    if let Some(pair) = pair {
                        overlay.apply_image(&pair.fetch(&tip)?, &tip, false)?;
                    } else {
                        overlay.fold(&queue, &tip, false)?;
                    }
                    let end = Instant::now();
                    applied.push((end, end - start));
                    progress.store(tip.n, Ordering::Release);
                }
                Ok(applied)
            });
            let origin = Instant::now();
            if let Some(start) = offers.start {
                start.send(origin).map_err(|_| BAD)?;
            }
            let mut calls = Vec::with_capacity(count as usize);
            let mut peak = 0;
            for i in 0..count {
                let due = origin + PERIOD * i as u32;
                thread::sleep(due.saturating_duration_since(Instant::now()));
                let issued = Instant::now();
                let folded = counter.load(Ordering::Acquire);
                let (tip, phase) = match self {
                    Self::Ordinary => {
                        let reply = issue(db, old, i + 1, count, &gate.replies)?;
                        let ordinary = issued.elapsed();
                        gate.replies.push(reply);
                        (
                            None,
                            Phases {
                                ordinary,
                                ..Default::default()
                            },
                        )
                    }
                    Self::Files | Self::Slots => {
                        let (tip, times) = gate.measured(
                            db,
                            old,
                            count,
                            folded,
                            |gate, tip, body, marker, bill| {
                                if let Some(bank) = pair {
                                    bank.persist(tip, body, marker, bill)
                                } else {
                                    gate.files(tip, body, marker, bill)
                                }
                            },
                        )?;
                        peak = peak.max(tip.n - folded);
                        (Some(tip), times)
                    }
                };
                calls.push(Sample {
                    due,
                    issued,
                    replied: Instant::now(),
                    phase,
                });
                if let Some(tip) = tip
                    && i + 2 < count
                {
                    sender.send(tip).map_err(|_| Error::NeedsRecovery)?;
                }
            }
            drop(sender);
            let applied = worker.join().unwrap()?;
            let scheduled = if self == Self::Ordinary { 0 } else { count - 2 };
            ensure(applied.len() as u64 == scheduled && peak <= LIMIT, BAD)?;
            let trace = Trace {
                calls,
                applied,
                peak,
                arm: self,
            };
            let expected = match self {
                Self::Ordinary => (0, 0),
                Self::Files => (2, 2),
                Self::Slots => (2, 0),
            };
            ensure(
                trace
                    .calls
                    .iter()
                    .all(|s| (s.phase.file_calls, s.phase.dir_calls) == expected),
                BAD,
            )?;
            Ok(trace)
        })
    }
}

#[test]
fn queued_offers_keep_their_original_deadline() {
    let begin = Instant::now();
    let calls = [(0, 15), (16, 48), (48, 63), (65, 84)]
        .into_iter()
        .enumerate()
        .map(|(i, (start, end))| Sample {
            due: begin + PERIOD * i as u32,
            issued: begin + Duration::from_millis(start),
            replied: begin + Duration::from_millis(end),
            phase: Phases::default(),
        })
        .collect();
    let trace = Trace {
        calls,
        applied: vec![],
        peak: 0,
        arm: Arm::Ordinary,
    };
    assert_eq!(trace.queued(1), (0, 0));
    assert_eq!(trace.queued(2), (0, 1));
    assert_eq!(trace.queued(3), (0, 1));
    assert_eq!(trace.queued(4), (1, 1));
}
