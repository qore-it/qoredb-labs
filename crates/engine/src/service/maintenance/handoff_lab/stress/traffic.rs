//! Fixed scheduled slots contending with one isolated maintenance turn.
use super::*;
use crate::service::{Request, dispatch::Session};
use std::sync::mpsc;

const SLOTS: usize = 1200;
const HORIZON: u64 = 2_000_000_000;
const LIMIT: u64 = 100_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Serialize)]
pub(super) struct Ack {
    pub slot: usize,
    pub due_ns: u64,
    pub issue_ns: u64,
    pub done_ns: u64,
    pub sequence: u64,
}

pub(super) fn request(slot: usize) -> CommitRequest {
    let id = format!("arrival-{slot}");
    one(&id, "x".repeat(1024))
}

fn lane(db: &Database, id: StoreId, start: Instant, n: usize) -> Vec<Ack> {
    let mut client = Session::default();
    let mut prev = 3;
    (n..SLOTS)
        .step_by(8)
        .map(|slot| {
            let due_ns = slot as u64 * 1_000_000_000 / 600;
            let offer = Request::Commit {
                request: request(slot),
            };
            let wait =
                (start + Duration::from_nanos(due_ns)).saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                thread::sleep(wait);
            }
            let issue_ns = ns(start, Instant::now());
            let reply = client.dispatch(db, offer, || false).unwrap();
            let done_ns = ns(start, Instant::now());
            assert!(due_ns <= issue_ns && issue_ns <= done_ns && done_ns <= 60_000_000_000);
            let value: Value = serde_json::from_slice(&reply).unwrap();
            assert_eq!(value["v"], 1);
            let ack: crate::Receipt = serde_json::from_value(value["result"].clone()).unwrap();
            assert_eq!((ack.store_id, ack.events), (id, 1));
            assert!(ack.sequence > prev);
            prev = ack.sequence;
            Ack {
                slot,
                due_ns,
                issue_ns,
                done_ns,
                sequence: ack.sequence,
            }
        })
        .collect()
}

pub(super) fn measure<T>(
    db: &Database,
    install: impl FnOnce(&mut dyn FnMut(Instant)) -> T,
) -> (Vec<Ack>, u64, T) {
    let id = db.reader.info().unwrap().store_id;
    thread::scope(|scope| {
        let mut workers = Vec::new();
        let mut clocks = Vec::new();
        let (ready, started) = mpsc::channel();
        for i in 0..8 {
            let (tx, rx) = mpsc::sync_channel(1);
            clocks.push(tx);
            let ready = ready.clone();
            workers.push(scope.spawn(move || {
                ready.send(()).unwrap();
                lane(db, id, rx.recv_timeout(TIMEOUT).expect("start clock"), i)
            }));
        }
        drop(ready);
        let deadline = Instant::now() + TIMEOUT;
        for _ in 0..8 {
            started
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
        }
        let mut signal = 0;
        let observation = install(&mut |origin| {
            assert_eq!(signal, 0);
            for clock in &clocks {
                clock.send(origin).unwrap();
            }
            signal = ns(origin, Instant::now());
        });
        drop(clocks);
        let mut acks = Vec::with_capacity(SLOTS);
        for handle in workers {
            acks.extend(handle.join().unwrap());
        }
        acks.sort_unstable_by_key(|a| a.sequence);
        assert_eq!(acks.len(), SLOTS);
        for (index, ack) in acks.iter().enumerate() {
            assert_eq!(ack.sequence, 4 + index as u64);
        }
        let stats = Session::default()
            .dispatch(db, Request::CommitStats {}, || false)
            .unwrap();
        let stats: Value = serde_json::from_slice(&stats).unwrap();
        let s = &stats["result"];
        println!("QOREDB_COST_PUBLICATION {s}");
        assert_eq!(s["requests"], SLOTS);
        assert_eq!(s["positions"], SLOTS);
        assert_eq!(s["group_size"], 8);
        for k in ["failed", "rejected", "replays"] {
            assert_eq!(s[k], 0);
        }
        let number = |key: &str| s[key].as_u64().unwrap();
        assert_eq!(
            number("durable_commits") - number("shared_commits") + number("shared_positions"),
            SLOTS as u64
        );
        assert!((1..=8).contains(&number("largest_group")));
        (acks, signal, observation)
    })
}

fn p99(arm: &Arm) -> u64 {
    let mut times: Vec<_> = arm.acks.iter().map(|a| a.done_ns - a.due_ns).collect();
    times.sort_unstable();
    times[(times.len() * 99).div_ceil(100) - 1]
}

fn late(arm: &Arm) -> usize {
    arm.acks.iter().filter(|a| a.done_ns > HORIZON).count()
}

fn passed(arm: &Arm) -> bool {
    let mut completions: Vec<_> = arm.acks.iter().map(|a| a.done_ns).collect();
    completions.push(0);
    completions.sort_unstable();
    late(arm) * 100 <= SLOTS
        && arm.acks.iter().all(|a| a.issue_ns <= HORIZON)
        && p99(arm) <= LIMIT
        && arm.event.hold_ns <= LIMIT
        && completions.windows(2).all(|p| p[1] - p[0] <= LIMIT)
}

pub(super) fn survived(control: &Arm, refresh: &Arm) -> bool {
    assert!(!control.refresh && refresh.refresh);
    writer_bounds(control, refresh)
}

pub(super) fn writer_bounds(control: &Arm, refresh: &Arm) -> bool {
    assert_eq!(control.delta, refresh.delta);
    assert_eq!(control.payload_bytes, refresh.payload_bytes);
    passed(control)
        && passed(refresh)
        && p99(refresh) <= p99(control) + 10_000_000
        && late(refresh) <= late(control) + 8
}
