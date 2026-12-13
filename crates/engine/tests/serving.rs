//! Clocked four-position service and independently installed serving state.
#[path = "serving/cluster.rs"]
mod cluster;
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "serving/workload.rs"]
mod workload;

use cluster::{Link, Service, Transfer};
use qoredb::handoff::branches::{Error, Select};
use qoredb::quorum::{Failure, Mode, Publication, Read, live::Learner};
use serde::Serialize;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};
use workload::{Step, Workload};

const INTERVAL: u64 = 125_000;
const GROUPS: u64 = 16;
const HORIZON: u64 = INTERVAL * GROUPS;
const WAIT: Duration = Duration::from_secs(15);

fn bytes(x: &impl Serialize) -> u64 {
    serde_json::to_vec(x).unwrap().len() as u64 + 4
}
fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}
fn at(t: Instant, offset: u64) {
    if let Some(remaining) =
        (t + Duration::from_micros(offset)).checked_duration_since(Instant::now())
    {
        thread::sleep(remaining);
    }
}

#[derive(Clone, Copy, Serialize)]
struct Cell {
    cold: u64,
    hot: bool,
    mode: Publication,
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
}

#[derive(Serialize)]
struct Maintenance {
    start: u64,
    end: u64,
    flush: [u64; 3],
    copy: Transfer,
}

fn arrivals(clock: Instant, tx: SyncSender<Arrival>) {
    for ordinal in 0..GROUPS {
        let due = ordinal * INTERVAL;
        at(clock, due);
        tx.try_send(Arrival {
            ordinal,
            due,
            sent: us(clock),
        })
        .expect("one bounded slot per scheduled group");
    }
}

fn maintain(
    link: Link,
    mut learner: Learner,
    clock: Instant,
    rx: Receiver<u64>,
    done: SyncSender<u64>,
) -> (Learner, Vec<Maintenance>) {
    let mut jobs = vec![];
    for n in 1..=GROUPS {
        let tip = rx.recv_timeout(WAIT).unwrap();
        let start = us(clock);
        let (flush, copy) = thread::scope(|s| {
            let worker = s.spawn(|| link.flush());
            let copy = link.copy(&mut learner, tip);
            (worker.join().unwrap(), copy)
        });
        assert_eq!(copy.through.slot, tip);
        assert_eq!(copy.before.slot + 4, tip);
        jobs.push(Maintenance {
            start,
            end: us(clock),
            flush,
            copy,
        });
        done.try_send(n).unwrap();
    }
    (learner, jobs)
}

fn stream(
    l: &mut Service,
    link: &Link,
    work: &mut Workload,
    learner: Learner,
    hot: bool,
    clock: Instant,
) -> (Vec<Call>, Vec<Maintenance>, Learner) {
    let (submit, offers) = mpsc::sync_channel(GROUPS as usize);
    let (send, receive) = mpsc::sync_channel(GROUPS as usize);
    let (confirm, ready) = mpsc::sync_channel(GROUPS as usize);
    let mut calls = vec![];
    let background = link.clone();
    let (learner, jobs) = thread::scope(|s| {
        let producer = s.spawn(move || arrivals(clock, submit));
        let installer = s.spawn(move || maintain(background, learner, clock, receive, confirm));
        for ordinal in 0..GROUPS {
            let offer = offers.recv_timeout(WAIT).unwrap();
            assert_eq!(offer.ordinal, ordinal);
            let start = us(clock);
            let (pressure, step) = match work.timed(l, ordinal, hot) {
                Ok(step) => (false, step),
                Err(Failure::Limit) if ordinal > 0 => {
                    while ready.recv_timeout(WAIT).unwrap() < ordinal {}
                    (true, work.timed(l, ordinal, hot).unwrap())
                }
                Err(e) => panic!("unexpected refusal at {ordinal}: {e:?}"),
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
            calls.push(Call {
                offer,
                start,
                submitted,
                ack,
                end: us(clock),
                pressure,
                step,
            });
            send.try_send(l.head().slot).unwrap();
        }
        producer.join().unwrap();
        installer.join().unwrap()
    });
    (calls, jobs, learner)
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

fn screen(calls: &[Call], jobs: &[Maintenance], resumed: u64) -> Screen {
    let completed = calls.iter().filter(|c| c.end <= HORIZON).count();
    let installed = jobs.iter().filter(|j| j.end <= HORIZON).count();
    let close_us = calls.iter().map(|c| c.ack - c.submitted).max().unwrap();
    let reply_us = calls.iter().map(|c| c.ack - c.offer.due).max().unwrap();
    let late_us = calls
        .iter()
        .map(|c| c.offer.sent - c.offer.due)
        .max()
        .unwrap();
    let elapsed = |start: u64, end: u64| end.min(HORIZON) - start.min(HORIZON);
    let foreground_us = calls.iter().map(|c| elapsed(c.start, c.end)).sum();
    let maintenance_us = jobs.iter().map(|j| elapsed(j.start, j.end)).sum();
    let drain_us = resumed - HORIZON;
    let pass = completed == GROUPS as usize
        && installed + 1 >= GROUPS as usize
        && close_us <= 40_000
        && reply_us <= 250_000
        && late_us <= 20_000
        && foreground_us <= HORIZON * 4 / 5
        && maintenance_us <= HORIZON * 4 / 5
        && drain_us <= 2_000_000;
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
    let setup = Instant::now();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("nodes");
    let (link, cfg, mut l) = Link::create(&root);
    let initial = l.head().clone();
    let mut work = Workload::seed(&mut l, cell.cold);
    assert_eq!(l.head().slot, cell.cold + 1);
    link.enable(cell.mode);
    let example = work.example(&mut l);
    let before = work.inspect(&l);
    let stalled = if cell.mode == Publication::Suffix {
        let mut t = l.begin(0, 0, 9_000_000).unwrap();
        t.put(99, 10, "not admitted").unwrap();
        let error = l.certify(Mode::Ordered, &[t]).unwrap_err();
        assert_eq!(error, Failure::Limit);
        Some(error)
    } else {
        None
    };
    let pending = link.positions([0, 1, 2]);
    link.flush();
    let durable = link.positions([0, 1, 2]);
    assert_eq!(before, work.inspect(&l));
    work.fork(&mut l, &before.first);
    work.erase(&mut l);
    assert_eq!(l.head().slot, cell.cold + 7);
    let stale = l
        .read(0, Read::Point(before.first.clone(), 7, Select::Latest))
        .unwrap_err();
    assert_eq!(stale, Failure::Rejected(Error::Stale));
    let current = work.inspect(&l);
    let stopped = link.positions([0, 1, 2]);
    let mut l = link.reopen(&root, cfg, cell.mode);
    let opened = link.positions([0, 1, 2]);
    assert_eq!(current, work.inspect(&l));
    let mut learner = Learner::open(&root.join("learner"), cfg).unwrap();
    let mut seed = vec![];
    while learner.base().unwrap().head != *l.head() {
        seed.push(link.copy(&mut learner, l.head().slot));
    }
    let base = link.positions([0, 1, 2]);
    link.take();
    let setup_us = us(setup);
    let clock = Instant::now();
    let (calls, jobs, learner) = stream(&mut l, &link, &mut work, learner, cell.hot, clock);
    at(clock, HORIZON);
    let active_us = us(clock);
    let traffic = link.take();
    let closed = link.positions([0, 1, 2]);
    for p in &closed {
        assert_eq!(p.snap.head, *l.head());
        assert_eq!(p.projection.debt, 0);
    }
    let (mut l, switched) = link.switch(&root, cell.mode, learner);
    let resumed = us(clock);
    let result = screen(&calls, &jobs, resumed);
    let groups = work.groups();
    assert_eq!(groups, GROUPS + 1);
    let post = work.finish(&mut l);
    assert_eq!(work.retried(), groups);
    assert_eq!(post.first, current.first);
    assert!(post.through.starts_with(&before.through));
    assert_eq!(post.through.last(), Some(&l.head().slot));
    link.flush();
    let pair = link.positions([0, 2]);
    let raw = link.preimages(initial, l.head());
    assert_eq!(l.head().slot, cell.cold + 72);
    println!(
        "serving-case {}",
        serde_json::json!({
            "cell":cell,"config":cfg,"example":example,"before":before,"pending":pending,"stalled":stalled,
            "durable":durable,"current":current,"stale":stale,"stopped":stopped,"opened":opened,
            "seed":seed,"setup_us":setup_us,"base":base,"calls":calls,"jobs":jobs,"active_us":active_us,
            "traffic":traffic,"closed":closed,"switch":switched,"resumed":resumed,"screen":result,
            "post":post,"pair":pair,"preimages":raw,"retried":work.retried(),"refusals":work.refusals(),
        })
    );
}

fn main() {
    let mut modes = [
        Publication::Pipeline,
        Publication::Grouped,
        Publication::Suffix,
    ];
    for cold in [0, 8] {
        for hot in [true, false] {
            for mode in modes {
                run(Cell { mode, cold, hot });
            }
            modes.rotate_left(1);
        }
    }
    println!("serving-complete: 12 cases");
}
