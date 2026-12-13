use std::collections::BTreeMap;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use qoredb::handoff::{Boundary, Group, Pin, Row};
use serde::Serialize;

use super::fixture::{check_moved, expected, final_checks, timed};
use super::processes::{Client, Cluster, Command};
use super::{Sample, since};

const PERIOD: u64 = 30_000;
const PAIRS: u64 = 16;

#[derive(Serialize)]
pub(super) struct Trace {
    start_us: u64,
    end_us: u64,
    offered_us: Vec<u64>,
    footprint: [[qoredb::StoreInfo; 3]; 2],
    verified_us: Vec<u64>,
    delivered: Vec<Group>,
    samples: Vec<Sample>,
    peak_queue: usize,
    peak_lag: usize,
    oldest_us: u64,
    p99_us: u64,
    service_us: u64,
    restart_us: u64,
    drain_us: u64,
    pass: bool,
}

fn subscribe(client: Client, rx: mpsc::Receiver<u64>) -> (Vec<(u64, Group)>, BTreeMap<u8, Row>) {
    let mut times = vec![];
    let mut projection = BTreeMap::new();
    for number in rx {
        let group = client.replay(number);
        assert_eq!(group.number, number);
        for (i, item) in group.items.iter().enumerate() {
            for (ordinal, c) in item.changes.iter().enumerate() {
                projection.insert(
                    c.key,
                    Row {
                        position: group.first + i as u64,
                        ordinal,
                        change: c.clone(),
                    },
                );
            }
        }
        times.push((since(client.origin), group));
    }
    (times, projection)
}

fn wait_offer(client: &Client, due: u64) {
    while let Some(delta) = due.checked_sub(since(client.origin)) {
        if delta == 0 {
            break;
        }
        thread::park_timeout(Duration::from_micros(delta));
    }
}

pub(super) fn exercise(cluster: &mut Cluster, pin: &Pin, mut samples: Vec<Sample>) -> Trace {
    let client = cluster.client.clone();
    let before = cluster.footprint();
    let (tx, rx) = mpsc::channel();
    let consumer = client.clone();
    let reader = thread::spawn(move || subscribe(consumer, rx));
    let start_at = client.log().len();
    let start_us = since(client.origin);
    let producer = client.clone();
    let (offer, arrivals) = mpsc::channel();
    let source = thread::spawn(move || {
        for i in 0..PAIRS {
            wait_offer(&producer, start_us + i * PERIOD);
            offer.send((i, since(producer.origin), timed(i))).unwrap();
        }
    });
    client.send("copy", Command::Copy).unwrap();
    let mut token = pin.clone();
    let mut offered_us = vec![];
    for (i, arrival, items) in arrivals {
        offered_us.push(arrival);
        let group = client.submit("timed", &token, &items);
        let ack_us = since(client.origin);
        let want = expected(pin.group + 4 + i, pin.through + 5 + 2 * i, items);
        assert_eq!(group, want);
        samples.push(Sample { ack_us, group });
        if i == 0 {
            token = cluster.interrupt(Command::Switch, Boundary::Fenced);
            assert_eq!(
                (token.epoch, token.group, token.through),
                (2, pin.group + 4, pin.through + 6)
            );
            for sample in &samples {
                tx.send(sample.group.number).unwrap();
            }
            check_moved(&client, pin);
        } else {
            tx.send(samples.last().unwrap().group.number).unwrap();
        }
    }
    source.join().unwrap();
    assert_eq!(offered_us.len(), PAIRS as usize);
    drop(tx);
    let (observations, projection) = reader.join().unwrap();
    let end_us = since(client.origin);
    assert_eq!(observations.len(), samples.len());
    let mut verified_us = vec![];
    let mut delivered = vec![];
    let mut oldest_us = 0;
    for ((verified, actual), sample) in observations.into_iter().zip(&samples) {
        assert_eq!(actual, sample.group);
        delivered.push(actual);
        oldest_us = oldest_us.max(verified - sample.ack_us);
        verified_us.push(verified);
    }
    let history: Vec<_> = samples.iter().flat_map(|s| &s.group.items).collect();
    for key in 0..=u8::MAX {
        let want = history
            .iter()
            .rev()
            .find_map(|item| item.changes.iter().find(|c| c.key == key));
        assert_eq!(projection.get(&key).map(|v| &v.change), want);
    }
    let service_us = client.log()[start_at..]
        .iter()
        .map(|e| e.service_us)
        .sum::<u64>();
    final_checks(cluster, pin);
    let after = cluster.footprint();
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(old.store_id, new.store_id);
        assert!(new.head > old.head);
    }
    let restart_us = client
        .log()
        .iter()
        .filter(|e| e.tag.starts_with("restart_"))
        .map(|e| e.end_us - e.start_us)
        .max()
        .unwrap();
    let mut peak_queue = 0;
    let mut p99_us = 0;
    for (index, sample) in samples[4..].iter().enumerate() {
        let due = start_us + PERIOD * index as u64;
        p99_us = p99_us.max(sample.ack_us - due);
        let arrived = ((sample.ack_us - start_us) / PERIOD + 1).min(PAIRS);
        peak_queue = peak_queue.max(arrived as usize - index);
    }
    let peak_lag = samples
        .iter()
        .enumerate()
        .map(|(i, s)| i + 1 - verified_us.iter().filter(|&&t| t < s.ack_us).count())
        .max()
        .unwrap();
    let drain_us = end_us - (start_us + (PAIRS - 1) * PERIOD);
    let pass = service_us <= 24_000 * PAIRS
        && p99_us <= 150_000
        && restart_us <= 2_000_000
        && drain_us <= 2_000_000;
    Trace {
        offered_us,
        footprint: [before, after],
        start_us,
        end_us,
        verified_us,
        delivered,
        samples,
        peak_queue,
        peak_lag,
        oldest_us,
        p99_us,
        service_us,
        restart_us,
        drain_us,
        pass,
    }
}
