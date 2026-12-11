use std::path::Path;

use serde::Serialize;

use super::{
    Arm, Lane, PERIOD_NS, ROTATE_EVERY,
    driver::{Offer, Trace},
    request,
};
use crate::two_unit::checkpoint::{MAX_DELTA_BYTES, MAX_RECORDS, disk};
use crate::{PageLimits, StoreInfo, VersionId};

#[derive(Serialize)]
pub(super) struct Recovery {
    pub verified_acks: u64,
    pub recovered_head: u64,
    pub newest_removed: Option<u64>,
    pub recovered_generation: Option<u64>,
    pub replay_records: Option<u64>,
    pub replay_bytes: Option<u64>,
}

pub(super) fn reopen_and_check(
    root: &Path,
    seeded: StoreInfo,
    offered: u64,
    trace: &Trace,
) -> Recovery {
    assert_eq!(trace.offers.len() as u64, offered);
    let mut prior_end = 0;
    for (index, offer) in trace.offers.iter().enumerate() {
        assert_eq!(offer.index, index as u64);
        assert_eq!(offer.due_ns, offer.index * PERIOD_NS);
        assert!(offer.start_ns >= offer.due_ns && offer.start_ns >= prior_end);
        assert!(offer.ack_or_refused_ns >= offer.start_ns);
        assert_ne!(offer.receipt.is_some(), offer.refusal.is_some());
        check_phases(trace.arm, offer);
        if offer.receipt.is_some() && trace.arm == Arm::Checkpoint {
            assert!((1..=MAX_DELTA_BYTES as u64).contains(&offer.journal_bytes));
        } else {
            assert_eq!(offer.journal_bytes, 0);
        }
        prior_end = offer.ack_or_refused_ns;
    }
    assert!(trace.elapsed_ns >= prior_end);
    let acks: Vec<_> = trace
        .offers
        .iter()
        .filter_map(|offer| offer.receipt.map(|receipt| (offer.index, receipt)))
        .collect();
    assert!(!acks.is_empty(), "no durable work to verify");
    let rotated = if trace.arm == Arm::Checkpoint {
        acks.len() as u64 / ROTATE_EVERY
    } else {
        0
    };
    assert_eq!(trace.rotations.len() as u64, rotated);
    for (i, rotation) in trace.rotations.iter().enumerate() {
        let finished = ((i as u64 + 1) * ROTATE_EVERY - 1) as usize;
        assert_eq!(rotation.after_offer, acks[finished].0);
        let offer = &trace.offers[rotation.after_offer as usize];
        assert!(rotation.start_ns >= offer.ack_or_refused_ns);
        assert!(rotation.end_ns >= rotation.start_ns && rotation.end_ns <= trace.elapsed_ns);
        if let Some(next) = trace.offers.get(rotation.after_offer as usize + 1) {
            assert!(next.start_ns >= rotation.end_ns);
        }
        assert!(rotation.checkpoint_bytes > 0);
    }

    let newest_removed = if trace.arm == Arm::Checkpoint {
        let newest = trace.newest_generation.expect("newest checkpoint");
        assert_eq!(newest, rotated + 1);
        assert_eq!(trace.tip, Some(acks.len() as u64));
        assert_eq!(
            trace.oldest_through,
            Some(rotated.saturating_sub(1) * ROTATE_EVERY)
        );
        std::fs::remove_file(disk::checkpoint_path(root, newest)).unwrap();
        Some(newest)
    } else {
        assert!(
            trace.newest_generation.is_none()
                && trace.tip.is_none()
                && trace.oldest_through.is_none()
        );
        None
    };

    let mut lane = Lane::open(root, trace.arm).expect("recover after real writer abort");
    let recovered = lane.info().unwrap();
    let admitted = acks.len() as u64;
    assert_eq!(recovered.store_id, seeded.store_id);
    assert_eq!(recovered.head, seeded.head + admitted);
    assert_eq!(recovered.events, seeded.events + admitted * 2);
    assert_eq!(
        recovered.logical_payload_bytes,
        seeded.logical_payload_bytes + admitted * 256
    );
    let tail = if let Lane::Checkpoint(store) = &lane {
        let work = store.recovery_work();
        assert!(work.available);
        assert_eq!(Some(work.newest_generation), newest_removed);
        assert_eq!(work.checkpoint_generation + 1, work.newest_generation);
        let records = admitted - trace.oldest_through.unwrap();
        assert_eq!(work.replayed_records, records);
        assert!(records <= MAX_RECORDS);
        let journal: u64 = acks
            .iter()
            .rev()
            .take(records as usize)
            .map(|(index, _)| trace.offers[*index as usize].journal_bytes)
            .sum();
        assert_eq!(work.replayed_bytes, journal);
        Some(work)
    } else {
        None
    };

    let cut = lane.pin(None).unwrap();
    let mut after = seeded.head;
    let mut visited = 0;
    loop {
        let page = lane.feed(cut, after, PageLimits::default()).unwrap();
        for transaction in page.items {
            let &(index, receipt) = acks.get(visited).expect("unexpected published transaction");
            let expected = request(index);
            assert_eq!(receipt.store_id, seeded.store_id);
            assert_eq!(receipt.sequence, seeded.head + visited as u64 + 1);
            assert_eq!(receipt.events, 2);
            assert_eq!(transaction.sequence, receipt.sequence);
            assert_eq!(transaction.store_id, receipt.store_id);
            assert_eq!(transaction.request_id, expected.request_id);
            assert_eq!(transaction.events.len(), expected.mutations.len());
            for (ordinal, (version, mutation)) in transaction
                .events
                .iter()
                .zip(expected.mutations)
                .enumerate()
            {
                assert_eq!(
                    version.id,
                    VersionId {
                        transaction: receipt.sequence,
                        ordinal: ordinal as u16,
                    }
                );
                assert_eq!(version.entity, mutation.entity);
                assert_eq!(version.event_time, mutation.event_time);
                assert_eq!(version.operation, mutation.operation);
            }
            visited += 1;
        }
        match page.next {
            Some(next) => {
                assert!(next > after && next == seeded.head + visited as u64);
                after = next;
            }
            None => break,
        }
    }
    assert_eq!(visited, acks.len());
    let prior = lane.pin(Some(seeded.head)).unwrap();
    let last = request(acks.last().unwrap().0);
    for mutation in last.mutations {
        assert!(lane.point(prior, &mutation.entity).unwrap().is_none());
        let version = lane.point(cut, &mutation.entity).unwrap().unwrap();
        assert_eq!(version.id.transaction, recovered.head);
        assert_eq!(version.operation, mutation.operation);
    }
    for (index, receipt) in acks {
        assert_eq!(lane.commit(&request(index)).unwrap(), receipt);
    }
    assert_eq!(
        lane.info().unwrap(),
        recovered,
        "retries changed the recovered head"
    );
    Recovery {
        verified_acks: admitted,
        recovered_head: recovered.head,
        newest_removed,
        recovered_generation: tail.map(|work| work.checkpoint_generation),
        replay_records: tail.map(|work| work.replayed_records),
        replay_bytes: tail.map(|work| work.replayed_bytes),
    }
}

fn check_phases(arm: Arm, offer: &Offer) {
    let p = offer.phases;
    let sum = |parts: &[u64]| parts.iter().map(|ns| u128::from(*ns)).sum::<u128>();
    assert!(
        sum(&[
            p.payload.ns,
            p.catalog_commit.ns,
            p.redo_encoding.ns,
            p.journal.ns,
            p.root.ns,
        ]) <= u128::from(offer.ack_or_refused_ns - offer.start_ns)
    );
    assert!(sum(&[p.payload_file_sync.ns, p.payload_dir_sync.ns]) <= u128::from(p.payload.ns));
    assert!(sum(&[p.journal_file_sync.ns, p.journal_dir_sync.ns]) <= u128::from(p.journal.ns));
    assert!(sum(&[p.root_file_sync.ns, p.root_dir_sync.ns]) <= u128::from(p.root.ns));
    if offer.receipt.is_some() {
        let candidate = u64::from(arm == Arm::Checkpoint);
        assert_eq!(
            [
                p.payload.calls,
                p.catalog_commit.calls,
                p.redo_encoding.calls,
                p.journal.calls,
                p.root.calls,
                p.payload_file_sync.calls,
                p.payload_dir_sync.calls,
                p.journal_file_sync.calls,
                p.journal_dir_sync.calls,
                p.root_file_sync.calls,
                p.root_dir_sync.calls,
            ],
            [
                1, 1, candidate, candidate, candidate, 2, 2, candidate, candidate, candidate,
                candidate
            ],
            "{arm:?} offer {} did not cross the expected boundaries",
            offer.index
        );
    }
}
