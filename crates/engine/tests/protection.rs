//! Open-loop offers and separately clocked repair grants. Disposable histories only.
#[path = "live/cluster.rs"]
mod cluster;
#[path = "protection/copy.rs"]
mod copy;
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "protection/workload.rs"]
mod workload;

use cluster::Cluster;
use copy::Grant;
use qoredb::Receipt;
use qoredb::quorum::live::{self, Capacity, Layout, MAX_PIECE};
use qoredb::quorum::{Answer, Command, Failure, Read};
use serde::Serialize;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};
use workload::{Outcome, Workload};

pub(crate) trait Client {
    fn read(&mut self, actor: u32, read: Read) -> Result<Answer, Failure>;
    fn commit(&mut self, cmd: &Command) -> Result<Receipt, Failure>;
    fn lose_ack(&mut self, cmd: &Command);
}

const EPOCH: u64 = 125_000;
const LIMIT: u64 = 32 * EPOCH;
const CAP: Capacity = Capacity {
    available_bytes: 4 * MAX_PIECE as u64,
    incoming_bytes: 2 * MAX_PIECE as u64,
    installs: 4,
    arrivals: 2,
};

fn bytes(v: &impl Serialize) -> u64 {
    serde_json::to_vec(v).unwrap().len() as u64 + 4
}
fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}

fn at(origin: Instant, offset: u64) {
    let due = origin + Duration::from_micros(offset);
    if let Some(wait) = due.checked_duration_since(Instant::now()) {
        thread::sleep(wait);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
enum Arm {
    Follow,
    Periodic,
    Striped,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
enum Load {
    Steady,
    Burst,
    Overload,
}

#[derive(Clone, Copy, Serialize)]
struct Offer {
    due: u64,
    emitted: u64,
    ordinal: Option<u64>,
    refusal: Option<Failure>,
}

fn produce(tx: SyncSender<Offer>, load: Load, clock: Instant) -> Vec<Offer> {
    let mut out = Vec::new();
    let mut ordinal = 0;
    let mut budget = CAP.reserve(0).unwrap();
    for epoch in 0..32 {
        if epoch != 0 {
            budget.advance(epoch).unwrap()
        }
        let (count, spacing) = match load {
            Load::Steady => (2, 62_500),
            Load::Burst => (2, 0),
            Load::Overload => (8, 15_625),
        };
        for i in 0..count {
            let due = epoch * EPOCH + i * spacing;
            at(clock, due);
            let emitted = us(clock);
            let admission = if load == Load::Overload {
                budget.admit_paced(MAX_PIECE as u64, i * spacing, EPOCH)
            } else {
                budget.admit(MAX_PIECE as u64)
            };
            let mut ticket = Offer {
                due,
                emitted,
                ordinal: None,
                refusal: admission.err(),
            };
            if admission.is_ok() {
                ordinal += 1;
                ticket.ordinal = Some(ordinal);
                tx.try_send(ticket)
                    .expect("the bounded trace has exactly 64 reserved positions");
            } else {
                assert_eq!(admission, Err(Failure::Limit));
                assert_eq!(load, Load::Overload);
            }
            out.push(ticket);
        }
        assert_eq!(budget.remaining().0.decisions, 0);
    }
    out
}

#[derive(Serialize)]
struct Reply {
    start: u64,
    ack: u64,
    end: u64,
    answer: Outcome,
}

fn foreground(
    rx: Receiver<Offer>,
    c: &mut Cluster,
    model: &mut Workload,
    root: &Path,
    clock: Instant,
) -> (Vec<Reply>, [u64; 2]) {
    let mut replies = vec![];
    let mut lost = [0; 2];
    for id in 1..=64 {
        let request = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(request.ordinal, Some(id));
        let start = us(clock);
        let answer = model.transact(c, id);
        assert_eq!(answer.receipt.sequence, 8 + id);
        let ack = answer
            .ack
            .duration_since(clock)
            .as_micros()
            .try_into()
            .unwrap();
        replies.push(Reply {
            start,
            ack,
            end: us(clock),
            answer,
        });
        if id == 16 {
            lost[0] = us(clock);
            c.remove(root);
            assert_eq!(c.minority(), Failure::NoQuorum);
            lost[1] = us(clock);
        }
    }
    (replies, lost)
}

#[derive(Serialize)]
struct Screen {
    offered: usize,
    admitted: usize,
    refused: usize,
    completed: usize,
    late: u64,
    latency: u64,
    peak: usize,
    age: u64,
    debt: Vec<usize>,
    foreground_us: u64,
    repair_us: u64,
    drain_switch_us: u64,
    pass: bool,
}

fn screen(
    offers: &[Offer],
    replies: &[Reply],
    grants: &[Grant],
    lost: [u64; 2],
    switched: u64,
) -> Screen {
    let admitted: Vec<_> = offers.iter().filter(|r| r.ordinal.is_some()).collect();
    let late = offers.iter().map(|r| r.emitted - r.due).max().unwrap();
    let latency = replies
        .iter()
        .zip(&admitted)
        .map(|(r, t)| r.ack - t.due)
        .max()
        .unwrap();
    let completed = replies.iter().filter(|r| r.end <= LIMIT).count();
    let during = |start: u64, end: u64| end.min(LIMIT) - start.min(LIMIT);
    let foreground_us =
        replies.iter().map(|r| during(r.start, r.end)).sum::<u64>() + during(lost[0], lost[1]);
    let repair_us = grants.iter().map(|g| during(g.start, g.end)).sum::<u64>();
    let covered = |at| {
        grants
            .iter()
            .filter(|g| g.end <= at)
            .map(|g| g.sizes.len())
            .sum::<usize>()
    };
    let debt: Vec<_> = (1..=32)
        .map(|epoch| {
            let horizon = epoch * EPOCH;
            let n = replies.iter().filter(|r| r.ack <= horizon).count();
            n.saturating_sub(covered(horizon))
        })
        .collect();
    let mut peak = 0;
    let mut age = 0;
    for (i, r) in replies.iter().enumerate().filter(|(_, r)| r.ack <= LIMIT) {
        peak = peak.max((i + 1).saturating_sub(covered(r.ack)));
        let until = grants
            .iter()
            .find(|g| g.head.slot >= 9 + i as u64)
            .map_or(LIMIT, |g| g.end.min(LIMIT));
        age = age.max(until.saturating_sub(r.ack));
    }
    let drain_switch_us = switched - LIMIT;
    let pass = admitted.len() == 64
        && completed == 64
        && late <= 20_000
        && latency <= 250_000
        && foreground_us <= LIMIT * 4 / 5
        && repair_us <= LIMIT * 4 / 5
        && peak <= 20
        && age <= 1_500_000
        && debt[31] <= 2
        && debt[24..].iter().filter(|d| **d <= 2).count() >= 6
        && drain_switch_us <= 2_000_000;
    Screen {
        offered: offers.len(),
        admitted: admitted.len(),
        refused: offers.len() - admitted.len(),
        completed,
        late,
        latency,
        peak,
        age,
        debt,
        foreground_us,
        repair_us,
        drain_switch_us,
        pass,
    }
}

fn run(arm: Arm, load: Load) {
    let setup = Instant::now();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("nodes");
    let target = root.join("learner");
    let mut c = if arm == Arm::Striped {
        let cfg = live::bootstrap_with(&root, [10, 20, 30], Layout::Striped).unwrap();
        Cluster::start(&root, cfg)
    } else {
        Cluster::new(&root)
    };
    let config = c.config;
    let mut model = Workload::seed(&mut c);
    let link = c.link.clone();
    let repair = copy::seed(&link, &target, config, setup);
    let initial = c.pair([1, 2]);
    let prior_traffic = c.peer_bytes();
    let setup_us = us(setup);
    let (tx, rx) = mpsc::sync_channel(64);
    let clock = Instant::now();
    let (offers, replies, lost, mut repair) = thread::scope(|scope| {
        let writer = scope.spawn(move || produce(tx, load, clock));
        let worker = scope.spawn(|| repair.run(link, &target, config, arm, clock));
        let (replies, lost) = foreground(rx, &mut c, &mut model, &root, clock);
        (
            writer.join().unwrap(),
            replies,
            lost,
            worker.join().unwrap(),
        )
    });
    at(clock, LIMIT);
    let active_us = us(clock);
    let drain = repair.drain(&c.link, clock);
    let donors = c.pair([1, 2]);
    let ready = repair.target.snapshot().unwrap();
    assert_eq!(ready.head, donors[0].head);
    let barrier = us(clock);
    let switched = c.switch(repair.target);
    let resumed = us(clock);
    let peer_bytes = c.peer_bytes() - prior_traffic;
    let final_answer = model.finish(&mut c);
    let final_pair = c.pair([0, 2]);
    assert_eq!(final_pair[0].head.slot, 73);
    let result = screen(&offers, &replies, &repair.ticks, lost, resumed);
    println!(
        "protection-case {}",
        serde_json::json!({
            "arm":arm,"load":load,"config":config,"setup_us":setup_us,"empty":repair.initial,
            "seed":repair.setup,"initial":initial,"offers":offers,"replies":replies,"lost":lost,
            "ticks":repair.ticks,"reopened":repair.resumed,"active_us":active_us,"drain":drain,
            "donors":donors,"ready":ready,"barrier":barrier,"resumed":resumed,"switched":switched,
            "final_answer":final_answer,"final_pair":final_pair,"preimages":c.preimages,
            "recovery":c.recovery,"peer_bytes":peer_bytes,"screen":result,
        })
    );
}

fn main() {
    let mut arms = [Arm::Follow, Arm::Periodic, Arm::Striped];
    for load in [Load::Steady, Load::Burst, Load::Overload] {
        for arm in arms {
            run(arm, load)
        }
        arms.rotate_left(1);
    }
    println!("protection-complete: 9 cases");
}
