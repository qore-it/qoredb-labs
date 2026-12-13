//! Live 010: disposable local copy-loss and repair experiment.
#[path = "live/cluster.rs"]
mod cluster;
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "handoff/transport.rs"]
mod transport;
#[path = "live/worker.rs"]
mod worker;
#[path = "live/workload/mod.rs"]
mod workload;

use cluster::Cluster;
use qoredb::Receipt;
use qoredb::quorum::{Answer, Command, Failure, Read, Replica, Snapshot};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;
use worker::{Copy, Task};
use workload::{Step, Workload};

pub(crate) trait Client {
    fn read(&mut self, actor: u32, read: Read) -> Result<Answer, Failure>;
    fn commit(&mut self, cmd: &Command) -> Result<Receipt, Failure>;
    fn lose_ack(&mut self, cmd: &Command);
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
enum Arm {
    Snapshot,
    Replay,
    Units,
}

#[derive(Serialize, Debug, Clone, Copy)]
struct Cell {
    arm: Arm,
    cold: u64,
    sparse: bool,
}

fn bytes(item: &impl Serialize) -> u64 {
    serde_json::to_vec(item).unwrap().len() as u64 + 4
}

fn us(start: Instant) -> u64 {
    start.elapsed().as_micros().try_into().unwrap()
}

#[derive(Serialize)]
struct Round {
    sent_us: u64,
    dispatch_us: u64,
    confirmed_us: u64,
    offered_us: Option<u64>,
    replied_us: Option<u64>,
    served_us: Option<u64>,
    foreground: Option<Step>,
    target: Snapshot,
    tip: u64,
    debt: u64,
    age_us: u64,
    applied: Vec<worker::Applied>,
    request_bytes: u64,
    response_bytes: u64,
}

fn run(cell: Cell) {
    let started = Instant::now();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("nodes");
    let root = root.as_path();
    let mut c = Cluster::new(root);
    let config = c.config;
    let mut model = Workload::new();
    model.cold(&mut c, cell.cold);
    let base_bytes = worker::protect(root, &c, cell.cold);
    model.seed(&mut c);
    let (mut window, setup) = worker::prepare(root, &c, cell);
    let initial = c.pair([1, 2]);
    assert_eq!(window.through(), &initial[0].head);
    let setup_us = us(started);
    let prior_traffic = c.peer_bytes();
    let clock = Instant::now();
    c.remove(root);
    let minority = c.minority();
    assert_eq!(minority, Failure::NoQuorum);
    let mut copier = Copy::start(root);
    let mut controls = vec![];
    let mut begin = |copy: &Copy, w: &qoredb::quorum::live::Window| {
        let begin = Task::Begin(w.clone());
        let r = copy.run(&begin);
        controls.push(serde_json::json!({
            "cut":w, "snapshot":r.snap, "bytes":bytes(&begin)+bytes(&r)
        }));
        r
    };
    let mut progress = begin(&copier, &window).base;
    let mut age = vec![0u64; 7];
    let mut rounds = vec![];
    let mut deaths = vec![];
    let mut total = 0;
    let mut gap = 7;
    let mut transferred = 0;
    let mut staleness = 0;
    let mut previous = 0;
    for (end, offer) in [
        (1, 8),
        (2, 9),
        (4, 10),
        (6, 11),
        (7, 0),
        (9, 12),
        (11, 13),
        (13, 0),
    ] {
        if previous == 7 || previous == 11 {
            window = c.pin(progress);
            progress = begin(&copier, &window).base;
        }
        assert_eq!(progress.head.slot, cell.cold + previous);
        let sent_us = us(clock);
        let task = worker::batch(&c, cell, &window, previous, end);
        let request_bytes = bytes(&task);
        let mut offered_us = None;
        let mut served_us = None;
        let mut foreground = None;
        let mut serve = || {
            if offer != 0 {
                offered_us = Some(us(clock));
                foreground = Some(model.advance(&mut c, offer));
                served_us = Some(us(clock));
            }
        };
        let (r, dispatch_us, confirmed_us) = if end == 2 {
            let dispatch = us(clock);
            let r = copier.run(&task);
            let at = us(clock);
            copier.stop();
            deaths.push(us(clock));
            assert!(matches!(
                Replica::open(&root.join("learner"), config, 0),
                Err(Failure::Stale)
            ));
            serve();
            copier = Copy::start(root);
            deaths.push(us(clock));
            let reopened = begin(&copier, &window);
            assert_eq!(reopened.base, r.base);
            assert_eq!(reopened.snap.work.replayed, 0);
            (r, dispatch, at)
        } else {
            std::thread::scope(|scope| {
                let job = scope.spawn(|| {
                    let dispatch = us(clock);
                    let r = copier.run(&task);
                    (r, dispatch, us(clock))
                });
                serve();
                job.join().unwrap()
            })
        };
        let response_bytes = bytes(&r);
        assert_eq!(r.snap.head.slot, cell.cold + end);
        assert_eq!(r.snap.work.votes, 0);
        let age_us = confirmed_us - age[previous as usize];
        staleness = staleness.max(age_us);
        // Conservative exposure: from offer until confirmation is observed.
        let before = age.len() as u64 - previous;
        gap = gap.max(before + u64::from(offered_us.is_some_and(|at| at <= confirmed_us)));
        if let Some(at) = offered_us {
            age.push(at);
        }
        let tip = c.pair([1, 2])[0].head.slot;
        assert_eq!(tip, cell.cold + age.len() as u64);
        transferred += request_bytes + response_bytes;
        total += r.applied.iter().map(|p| p.bytes).sum::<u64>();
        rounds.push(Round {
            sent_us,
            dispatch_us,
            confirmed_us,
            offered_us,
            replied_us: offered_us.map(|_| {
                c.ack
                    .unwrap()
                    .duration_since(clock)
                    .as_micros()
                    .try_into()
                    .unwrap()
            }),
            served_us,
            foreground,
            target: r.snap.clone(),
            tip,
            debt: tip - r.snap.head.slot,
            age_us,
            applied: r.applied,
            request_bytes,
            response_bytes,
        });
        previous = end;
        progress = r.base;
    }
    let target = copier.reopen(config);
    let before_switch = target.snapshot().unwrap();
    let donors = c.pair([1, 2]);
    assert_eq!(before_switch.head, donors[0].head);
    assert_eq!(before_switch.work.replayed, 0);
    let barrier = Instant::now();
    let switched = c.switch(target);
    let switch_us = us(barrier);
    let elapsed_us = us(clock);
    let peer_bytes = c.peer_bytes() - prior_traffic;
    let finished = model.finish(&mut c);
    let final_pair = c.pair([0, 2]);
    assert_eq!(final_pair[0].head.slot, cell.cold + 14);
    let max_ack = rounds
        .iter()
        .filter_map(|r| r.foreground.as_ref().map(|s| s.ack_us))
        .chain([finished.ack_us])
        .max()
        .unwrap();
    let control_bytes: u64 = controls.iter().map(|v| v["bytes"].as_u64().unwrap()).sum();
    let transfer = transferred + control_bytes;
    let pass = gap <= 8
        && max_ack <= 250_000
        && switch_us <= 2_000_000
        && elapsed_us <= 15_000_000
        && staleness <= 15_000_000
        && transfer + setup.cache_bytes <= 32 * 1024 * 1024;
    println!(
        "live-case {}",
        serde_json::json!({
            "cell":cell,"config":config,"setup":setup,"base_bytes":base_bytes,"setup_us":setup_us,
            "preimages":c.preimages,
            "initial":initial,"minority":minority,"cuts":controls,"rounds":rounds,"killed":deaths,
            "recovery":c.recovery,"target":before_switch,"donors":donors,"switch":switched,
            "finished":finished,"final_pair":final_pair,"transfer":transfer,"piece_bytes":total,
            "peer_bytes":peer_bytes,"max_gap":gap,"max_age_us":staleness,"max_ack":max_ack,
            "elapsed_us":elapsed_us,"switch_us":switch_us,"pass":pass,
        })
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        worker::child(Path::new(&root));
        return;
    }
    let mut arms = [Arm::Snapshot, Arm::Replay, Arm::Units];
    for cold in [0, 16] {
        for sparse in [false, true] {
            for arm in arms {
                run(Cell { arm, cold, sparse });
            }
            arms.rotate_left(1);
        }
    }
    println!("live-complete: 12 cases");
}
