//! Closed prefixes with and without a second blocking ledger write.
#[path = "serving/cluster.rs"]
mod cluster;
#[path = "closure/crash.rs"]
mod crash;
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "handoff/transport.rs"]
mod transport;
#[path = "serving/workload.rs"]
mod workload;

use cluster::{Link, Service, Transfer};
use qoredb::handoff::branches::{Error, Select};
use qoredb::quorum::live::{self, Layout, Learner};
use qoredb::quorum::*;
use serde::Serialize;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};
use workload::{Step, Workload};

const INTERVAL: u64 = 125_000;
const HORIZON: u64 = 16 * INTERVAL;
const WAIT: Duration = Duration::from_secs(20);

fn bootstrap(root: &Path, mode: Closure) -> Config {
    let layout = if mode == Closure::Frontier {
        Layout::Protected
    } else {
        Layout::Inline
    };
    live::bootstrap_with(root, [10, 20, 30], layout).unwrap()
}
fn bytes(x: &impl Serialize) -> u64 {
    serde_json::to_vec(x).unwrap().len() as u64 + 4
}
fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}
fn at(t: Instant, due: u64) {
    if let Some(left) = (t + Duration::from_micros(due)).checked_duration_since(Instant::now()) {
        thread::sleep(left);
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
struct Cell {
    mode: Closure,
    cold: u64,
    burst: bool,
    hot: bool,
}

#[derive(Serialize)]
struct Arrival {
    ordinal: u64,
    due: u64,
    sent: u64,
}

#[derive(Serialize)]
struct Call {
    offer: Arrival,
    start: u64,
    submitted: u64,
    ack: u64,
    end: u64,
    pressure: bool,
    step: Step,
    proofs: [ClosureState; 3],
}

#[derive(Serialize)]
struct Grant {
    start: u64,
    end: u64,
    flush: [u64; 3],
}

#[derive(Serialize)]
struct Job {
    start: u64,
    end: u64,
    copy: Transfer,
}

fn offers(clock: Instant, burst: bool, tx: SyncSender<Arrival>) {
    for ordinal in 0..16 {
        let due = if burst {
            ordinal / 2 * 2 * INTERVAL
        } else {
            ordinal * INTERVAL
        };
        at(clock, due);
        tx.try_send(Arrival {
            ordinal,
            due,
            sent: us(clock),
        })
        .unwrap();
    }
}

struct Background {
    learner: Learner,
    grants: Vec<Grant>,
    jobs: Vec<Job>,
}

impl Background {
    fn run(mut self, link: Link, clock: Instant, rx: Receiver<u64>, done: SyncSender<u64>) -> Self {
        for i in 0..8 {
            let tip = rx.recv_timeout(WAIT).unwrap();
            let start = us(clock);
            let flush = thread::scope(|scope| {
                let writer = scope.spawn(|| link.flush());
                for ceiling in [tip - 4, tip] {
                    let start = us(clock);
                    let copy = link.copy(&mut self.learner, ceiling);
                    assert_eq!(copy.through.slot, ceiling);
                    self.jobs.push(Job {
                        start,
                        end: us(clock),
                        copy,
                    });
                }
                writer.join().unwrap()
            });
            self.grants.push(Grant {
                start,
                end: us(clock),
                flush,
            });
            done.try_send(2 * i + 2).unwrap();
        }
        self
    }
}

fn proofs(link: &Link) -> [ClosureState; 3] {
    [0, 1, 2].map(|i| link.with(i, |r| r.closure().unwrap()))
}

fn stream(
    c: Cell,
    link: &Link,
    l: &mut Service,
    w: &mut Workload,
    learner: Learner,
    clock: Instant,
) -> (Vec<Call>, Background) {
    let (submit, receive) = mpsc::sync_channel(16);
    let (schedule, rx) = mpsc::sync_channel(8);
    let (notices, confirm) = mpsc::sync_channel(8);
    let mut calls = vec![];
    let background = Background {
        learner,
        jobs: Vec::new(),
        grants: Vec::new(),
    };
    let worker = link.clone();
    let complete = thread::scope(|scope| {
        let producer = scope.spawn(move || offers(clock, c.burst, submit));
        let installer = scope.spawn(move || background.run(worker, clock, rx, notices));
        for i in 0..16 {
            let offer = receive.recv_timeout(WAIT).unwrap();
            assert_eq!(offer.ordinal, i);
            let start = us(clock);
            let (step, pressure) = match w.timed(l, i, c.hot) {
                Ok(t) => (t, false),
                Err(Failure::Limit) if i > 0 && i % 2 == 0 => {
                    while confirm.recv_timeout(WAIT).unwrap() < i {}
                    (w.timed(l, i, c.hot).unwrap(), true)
                }
                Err(e) => panic!("unplanned failure {e:?} at {i}"),
            };
            let submitted: u64 = step
                .start
                .duration_since(clock)
                .as_micros()
                .try_into()
                .unwrap();
            let ack: u64 = step
                .ack
                .duration_since(clock)
                .as_micros()
                .try_into()
                .unwrap();
            assert!((ack - submitted).abs_diff(step.elapsed_us()) <= 1);
            let proofs = proofs(link);
            calls.push(Call {
                offer,
                start,
                submitted,
                ack,
                end: us(clock),
                pressure,
                step,
                proofs,
            });
            if i % 2 == 1 {
                schedule.try_send(l.head().slot).unwrap();
            }
        }
        producer.join().unwrap();
        installer.join().unwrap()
    });
    (calls, complete)
}

#[derive(Serialize)]
struct Screen {
    completed: usize,
    installed: usize,
    close_us: u64,
    reply_us: u64,
    late_us: u64,
    foreground_us: u64,
    maintenance_us: u64,
    drain_us: u64,
    pass: bool,
}

fn screen(calls: &[Call], grants: &[Grant], resumed: u64, takeover: u64) -> Screen {
    let completed = calls.iter().filter(|c| c.end <= HORIZON).count();
    let installed = grants.iter().filter(|g| g.end <= HORIZON).count();
    let close_us = calls.iter().map(|c| c.ack - c.submitted).max().unwrap();
    let reply_us = calls.iter().map(|c| c.ack - c.offer.due).max().unwrap();
    let late_us = calls
        .iter()
        .map(|c| c.offer.sent - c.offer.due)
        .max()
        .unwrap();
    let used = |start: u64, end: u64| end.min(HORIZON) - start.min(HORIZON);
    let foreground_us = calls.iter().map(|c| used(c.start, c.end)).sum();
    let maintenance_us = grants.iter().map(|g| used(g.start, g.end)).sum();
    let drain_us = resumed - HORIZON;
    let pass = completed == 16
        && installed >= 7
        && close_us <= 40_000
        && reply_us <= 250_000
        && late_us <= 20_000
        && foreground_us <= 1_600_000
        && maintenance_us <= 1_600_000
        && drain_us <= 2_000_000
        && takeover <= 2_000_000;
    Screen {
        completed,
        installed,
        close_us,
        reply_us,
        late_us,
        foreground_us,
        maintenance_us,
        drain_us,
        pass,
    }
}

fn run(cell: Cell) {
    let crash = crash::exercise(cell.mode, cell.burst);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("nodes");
    let (link, config, mut l) = if cell.mode == Closure::Frontier {
        Link::start(&root, bootstrap(&root, cell.mode))
    } else {
        Link::create(&root)
    };
    let genesis = l.head().clone();
    let mut w = Workload::seed(&mut l, cell.cold);
    link.enable(Publication::Suffix);
    let example = w.example(&mut l);
    let before = w.inspect(&l);
    let pending = link.positions([0, 1, 2]);
    link.flush();
    let durable = link.positions([0, 1, 2]);
    assert_eq!(before, w.inspect(&l));
    w.fork(&mut l, &before.first);
    w.erase(&mut l);
    let stale = l
        .read(0, Read::Point(before.first.clone(), 7, Select::Latest))
        .unwrap_err();
    assert_eq!(stale, Failure::Rejected(Error::Stale));
    let current = w.inspect(&l);
    let stopped = link.positions([0, 1, 2]);
    let mut l = link.reopen(&root, config, Publication::Suffix);
    let opened = link.positions([0, 1, 2]);
    assert_eq!(current, w.inspect(&l));
    let mut learner = Learner::open(&root.join("learner"), config).unwrap();
    let mut seed = vec![];
    while learner.base().unwrap().head != *l.head() {
        seed.push(link.copy(&mut learner, l.head().slot));
    }
    for id in 0..3 {
        link.with(id, |r| r.use_closure(cell.mode).unwrap());
    }
    let base = link.positions([0, 1, 2]);
    let seeded = (learner.snapshot().unwrap(), learner.persistence());
    link.take();
    let clock = Instant::now();
    let (calls, background) = stream(cell, &link, &mut l, &mut w, learner, clock);
    at(clock, HORIZON);
    let active_us = us(clock);
    let traffic = link.take();
    let closed = link.positions([0, 1, 2]);
    let settled = proofs(&link);
    let copied = background.learner.persistence();
    assert!(
        settled
            .iter()
            .all(|s| s.durable == *l.head() && s.debt == 0)
    );
    assert!(
        closed
            .iter()
            .all(|p| p.snap.head == *l.head() && p.projection.debt == 0)
    );
    let (mut l, switched) = link.switch(&root, Publication::Suffix, background.learner);
    let resumed = us(clock);
    let screen = screen(&calls, &background.grants, resumed, crash.elapsed_us);
    link.with(0, |r| r.use_closure(cell.mode).unwrap());
    assert_eq!(w.groups(), 17);
    let post = w.finish(&mut l);
    assert_eq!(post.first, current.first);
    assert_eq!(w.retried(), 17);
    link.flush();
    let pair = link.positions([0, 2]);
    let preimages = link.preimages(genesis, l.head());
    assert_eq!(l.head().slot, cell.cold + 72);
    println!(
        "closure-case {}",
        serde_json::json!({
            "cell":cell,"config":config,"crash":crash,"example":example,"before":before,
            "pending":pending,"stalled":null,"durable":durable,"stale":stale,"current":current,
            "stopped":stopped,"opened":opened,"seed":seed,"base":base,"calls":calls,"jobs":background.jobs,
        "grants":background.grants,"active_us":active_us,"traffic":traffic,"closed":closed,
        "seeded":seeded,"copied":copied,
            "settled":settled,"switch":switched,"resumed":resumed,"screen":screen,
            "post":post,"pair":pair,"retried":w.retried(),"refusals":w.refusals(),"preimages":preimages,
        })
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        crash::child(Path::new(&root), args.next().unwrap().to_str().unwrap());
        return;
    }
    let mut modes = [
        Closure::Recorded,
        Closure::Overlap,
        Closure::Frontier,
        Closure::Carry,
    ];
    for burst in [false, true] {
        for hot in [true, false] {
            for mode in modes {
                run(Cell {
                    mode,
                    hot,
                    burst,
                    cold: 8,
                })
            }
            modes.rotate_left(1);
        }
    }
    println!("closure-complete: 16 cases");
}
