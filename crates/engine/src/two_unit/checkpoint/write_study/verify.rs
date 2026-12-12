use std::path::Path;

use serde::Serialize;

use super::{Arm, Lane, PERIOD_NS, ROTATE_EVERY, driver::Trace, request};
use crate::ack_trace::AckPhases;
use crate::two_unit::checkpoint::{MAX_DELTA_BYTES, MAX_RECORDS, disk};
use crate::{PageLimits, Receipt, StoreInfo, VersionId};

#[derive(Serialize)]
pub(super) struct Recovery {
    pub verified_acks: u64,
    pub recovered_head: u64,
    pub newest_removed: Option<u64>,
    pub recovered_generation: Option<u64>,
    pub replay_records: Option<u64>,
    pub replay_bytes: Option<u64>,
}

pub(super) struct AcknowledgedOffer {
    pub index: u64,
    pub receipt: Receipt,
    pub journal_bytes: u64,
}

#[derive(Clone, Copy)]
pub(super) struct PublishedTip {
    pub newest_generation: u64,
    pub index: u64,
    pub oldest_through: u64,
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
        check_phases(
            trace.arm,
            offer.phases,
            offer.ack_or_refused_ns - offer.start_ns,
            u64::from(offer.receipt.is_some()),
        );
        if offer.receipt.is_some() {
            match trace.arm {
                Arm::Reference => assert_eq!(offer.journal_bytes, 0),
                Arm::Checkpoint => {
                    assert!((1..=MAX_DELTA_BYTES as u64).contains(&offer.journal_bytes))
                }
                Arm::Fused => assert!(offer.journal_bytes > 0),
            }
        } else {
            assert_eq!(offer.journal_bytes, 0);
        }
        prior_end = offer.ack_or_refused_ns;
    }
    assert!(trace.elapsed_ns >= prior_end);
    let acks: Vec<_> = trace
        .offers
        .iter()
        .filter_map(|offer| {
            offer.receipt.map(|receipt| AcknowledgedOffer {
                index: offer.index,
                receipt,
                journal_bytes: offer.journal_bytes,
            })
        })
        .collect();
    assert!(!acks.is_empty(), "no durable work to verify");
    let rotated = if matches!(trace.arm, Arm::Checkpoint | Arm::Fused) {
        acks.len() as u64 / ROTATE_EVERY
    } else {
        0
    };
    assert_eq!(trace.rotations.len() as u64, rotated);
    for (i, rotation) in trace.rotations.iter().enumerate() {
        let finished = ((i as u64 + 1) * ROTATE_EVERY - 1) as usize;
        assert_eq!(rotation.after_offer, acks[finished].index);
        let offer = &trace.offers[rotation.after_offer as usize];
        assert!(rotation.start_ns >= offer.ack_or_refused_ns);
        assert!(rotation.end_ns >= rotation.start_ns && rotation.end_ns <= trace.elapsed_ns);
        if let Some(next) = trace.offers.get(rotation.after_offer as usize + 1) {
            assert!(next.start_ns >= rotation.end_ns);
        }
        assert!(rotation.checkpoint_bytes > 0);
    }

    let published = if matches!(trace.arm, Arm::Checkpoint | Arm::Fused) {
        let newest = trace.newest_generation.expect("newest checkpoint");
        assert_eq!(newest, rotated + 1);
        assert_eq!(trace.tip, Some(acks.len() as u64));
        assert_eq!(
            trace.oldest_through,
            Some(rotated.saturating_sub(1) * ROTATE_EVERY)
        );
        Some(PublishedTip {
            newest_generation: newest,
            index: trace.tip.unwrap(),
            oldest_through: trace.oldest_through.unwrap(),
        })
    } else {
        assert!(
            trace.newest_generation.is_none()
                && trace.tip.is_none()
                && trace.oldest_through.is_none()
        );
        None
    };
    recover_acknowledgements(root, seeded, trace.arm, &acks, published)
}

pub(super) fn recover_acknowledgements(
    root: &Path,
    seeded: StoreInfo,
    arm: Arm,
    acks: &[AcknowledgedOffer],
    published: Option<PublishedTip>,
) -> Recovery {
    assert!(!acks.is_empty());
    let newest_removed = published.map(|tip| {
        assert_eq!(tip.index, acks.len() as u64);
        std::fs::remove_file(disk::checkpoint_path(root, tip.newest_generation)).unwrap();
        tip.newest_generation
    });
    let mut lane = Lane::open(root, arm).expect("recover after real writer abort");
    let recovered = lane.info().unwrap();
    let admitted = acks.len() as u64;
    assert_eq!(recovered.store_id, seeded.store_id);
    assert_eq!(recovered.head, seeded.head + admitted);
    assert_eq!(recovered.events, seeded.events + admitted * 2);
    assert_eq!(
        recovered.logical_payload_bytes,
        seeded.logical_payload_bytes + admitted * 256
    );
    let tail = match &lane {
        Lane::Checkpoint(store) => {
            let work = store.recovery_work();
            assert!(work.available);
            assert_eq!(Some(work.newest_generation), newest_removed);
            assert_eq!(work.checkpoint_generation + 1, work.newest_generation);
            let records = admitted - published.unwrap().oldest_through;
            assert_eq!(work.replayed_records, records);
            assert!(records <= MAX_RECORDS);
            let journal: u64 = acks
                .iter()
                .rev()
                .take(records as usize)
                .map(|ack| ack.journal_bytes)
                .sum();
            assert_eq!(work.replayed_bytes, journal);
            Some(work)
        }
        Lane::Fused(store) => {
            let work = store.recovery_work();
            assert!(work.available);
            assert_eq!(Some(work.newest_generation), newest_removed);
            assert_eq!(work.checkpoint_generation + 1, work.newest_generation);
            let records = admitted - published.unwrap().oldest_through;
            assert_eq!(work.replayed_records, records);
            assert!(records <= MAX_RECORDS);
            let journal: u64 = acks
                .iter()
                .rev()
                .take(records as usize)
                .map(|ack| ack.journal_bytes)
                .sum();
            assert_eq!(work.replayed_bytes, journal);
            Some(work)
        }
        Lane::Reference(_) => None,
    };

    let cut = lane.pin(None).unwrap();
    let mut after = seeded.head;
    let mut visited = 0;
    loop {
        let page = lane.feed(cut, after, PageLimits::default()).unwrap();
        for transaction in page.items {
            let ack = acks.get(visited).expect("unexpected published transaction");
            let receipt = ack.receipt;
            let expected = request(ack.index);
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
    let last = request(acks.last().unwrap().index);
    for mutation in last.mutations {
        assert!(lane.point(prior, &mutation.entity).unwrap().is_none());
        let version = lane.point(cut, &mutation.entity).unwrap().unwrap();
        assert_eq!(version.id.transaction, recovered.head);
        assert_eq!(version.operation, mutation.operation);
    }
    for ack in acks {
        assert_eq!(lane.commit(&request(ack.index)).unwrap(), ack.receipt);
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

pub(super) fn check_phases(arm: Arm, p: AckPhases, elapsed_ns: u64, acked: u64) {
    match arm {
        Arm::Fused => check_fused_phases(p, elapsed_ns, acked),
        _ => check_phase_objects(
            arm,
            p,
            elapsed_ns,
            acked,
            acked * u64::from(arm == Arm::Checkpoint),
        ),
    }
}

/// One fused publication carries every member's payload copy and lane write.
/// Its single file sync is nested; no per-member journal or root barrier exists.
pub(super) fn check_fused_phases(p: AckPhases, elapsed_ns: u64, acked: u64) {
    let sum = |parts: &[u64]| parts.iter().map(|ns| u128::from(*ns)).sum::<u128>();
    assert!(
        sum(&[
            p.payload.ns,
            p.catalog_commit.ns,
            p.redo_encoding.ns,
            p.fused_publication.ns,
        ]) <= u128::from(elapsed_ns)
    );
    assert!(p.fused_file_sync.ns <= p.fused_publication.ns);
    assert!(p.fused_payload_copy.ns <= p.payload.ns);
    if acked > 0 {
        assert_eq!(
            [p.fused_publication.calls, p.fused_file_sync.calls],
            [1, 1],
            "a fused publication crosses one publication and one file sync"
        );
        assert_eq!(
            [
                p.payload.calls,
                p.catalog_commit.calls,
                p.redo_encoding.calls
            ],
            [acked, acked, acked],
            "each fused member copies one payload and encodes one catalog decision"
        );
        assert_eq!(
            [
                p.journal.calls,
                p.root.calls,
                p.payload_file_sync.calls,
                p.payload_dir_sync.calls,
                p.journal_file_sync.calls,
                p.journal_dir_sync.calls,
                p.root_file_sync.calls,
                p.root_dir_sync.calls,
            ],
            [0; 8],
            "a fused publication must not cross another file, directory or root barrier"
        );
    }
}

pub(super) fn check_phase_objects(
    arm: Arm,
    p: AckPhases,
    elapsed_ns: u64,
    acked: u64,
    journal_objects: u64,
) {
    let sum = |parts: &[u64]| parts.iter().map(|ns| u128::from(*ns)).sum::<u128>();
    assert!(
        sum(&[
            p.payload.ns,
            p.catalog_commit.ns,
            p.redo_encoding.ns,
            p.journal.ns,
            p.root.ns,
        ]) <= u128::from(elapsed_ns)
    );
    assert!(sum(&[p.payload_file_sync.ns, p.payload_dir_sync.ns]) <= u128::from(p.payload.ns));
    assert!(sum(&[p.journal_file_sync.ns, p.journal_dir_sync.ns]) <= u128::from(p.journal.ns));
    assert!(sum(&[p.root_file_sync.ns, p.root_dir_sync.ns]) <= u128::from(p.root.ns));
    if acked > 0 {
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
                acked,
                acked,
                candidate * acked,
                journal_objects,
                candidate,
                2 * acked,
                2 * acked,
                journal_objects,
                journal_objects,
                candidate,
                candidate
            ],
            "{arm:?} publication did not cross the expected boundaries"
        );
    }
}
