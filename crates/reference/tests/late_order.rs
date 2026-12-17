//! Late ordering: completed private inputs are staged without a position, ordered
//! only at a later caller turn, and recovered after real process crashes.
//!
//! Generated local histories on one host and one filesystem. Not a site claim.

#[path = "late_order/cluster.rs"]
mod cluster;
#[path = "late_order/crash.rs"]
mod crash;
#[path = "vote_order/suite.rs"]
mod vote_order;
#[path = "late_order/workload.rs"]
mod workload;

use cluster::Cluster;
use crash::{Crash, Phase};
use qoredb::quorum::{Closure, Failure, Mode, live};
use qoredb_reference::checked;
use workload::{BASE, TIP, UNRELATED};

/// The whole matrix runs on independently generated histories.
fn matrix(name: &str, phase: Phase, crash: Crash) {
    let temp = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for lost in [None, Some(0), Some(1), Some(2)] {
        if let Err(e) = crash::cell(temp.path(), phase, crash, lost) {
            failures.push(e);
        }
    }
    assert!(
        failures.is_empty(),
        "{name} failed {} of 4 cells: {}",
        failures.len(),
        failures.join("; ")
    );
}

#[test]
fn stage_crash_leaves_the_head_and_the_feed_unchanged() {
    if let Some(spec) = std::env::var_os("LATE_ORDER_CHILD") {
        crash::child(std::path::Path::new(&spec));
    }
    matrix("after private staging", Phase::Staged, Crash::Abort);
}

#[test]
fn acceptance_crash_recovers_the_deferred_run() {
    matrix("after majority acceptance", Phase::Accepted, Crash::Kill);
}

#[test]
fn ack_crash_recovers_before_any_flush() {
    matrix("after public ACK", Phase::Acked, Crash::Abort);
}

#[test]
fn staged_groups_order_against_the_current_head() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
    let cluster = Cluster::open(&db, config, None, None).unwrap();
    let mut leader = cluster.elect(config, 1).unwrap();

    workload::base(&mut leader).unwrap();
    assert_eq!(leader.head().slot, BASE);
    cluster.flush().unwrap();
    let (a, b) = workload::groups(&leader).unwrap();
    let group_a = checked(leader.stage_intents(&a)).unwrap();
    let group_b = checked(leader.stage_intents(&b)).unwrap();

    // Private staging allocates no slot and exposes no work.
    workload::check_staged_view(&leader).unwrap();

    // Another writer changes a witnessed version.
    let receipt = workload::unrelated(&mut leader).unwrap();
    assert_eq!(receipt.sequence, UNRELATED);

    let batch = checked(leader.order_intents(&[&group_a, &group_b])).unwrap();
    workload::check_batch(&batch, TIP).unwrap();
    workload::check_ordered_view(&leader).unwrap();
    workload::check_feed(&leader, TIP, &workload::committed_ordered()).unwrap();

    // Exact retry in chunks of at most four occupies no new position.
    for (chunk, at) in [(a.as_slice(), 0usize), (b.as_slice(), a.len())] {
        let retry = checked(leader.certify(Mode::Ordered, chunk)).unwrap();
        assert_eq!(retry.reused, vec![true; chunk.len()]);
        assert_eq!(
            retry.outcomes.as_slice(),
            &batch.outcomes[at..at + chunk.len()]
        );
    }
    assert_eq!(leader.head().slot, TIP);

    // Re-ordering the same handle replays it instead of allocating again.
    let again = checked(leader.order_intents(&[&group_a])).unwrap();
    assert_eq!(again.reused, vec![true; a.len()]);
    assert_eq!(leader.head().slot, TIP);

    // The deferred window covers exactly the accepted run and never exceeds eight.
    for state in cluster.closures().unwrap() {
        assert_eq!(state.policy, Closure::Carry);
        assert_eq!(state.durable.slot + state.debt, TIP, "{state:?}");
        assert!(state.debt <= 8, "{state:?}");
    }

    // A staged handle is term-local: a later term cannot order it.
    let mut next = cluster.elect(config, 2).unwrap();
    assert!(matches!(
        next.order_intents(&[&group_b]),
        Err(Failure::Stale)
    ));
    // Electing the later term flushed the carried proof.
    for state in cluster.closures().unwrap() {
        assert_eq!((state.durable.slot, state.debt), (TIP, 0), "{state:?}");
    }
    let fresh = workload::fresh(&next, 900).unwrap();
    let staged = checked(next.stage_intents(&fresh)).unwrap();
    let decided = checked(next.order_intents(&[&staged])).unwrap();
    assert_eq!(decided.reused, vec![false; fresh.len()]);
    assert_eq!(next.head().slot, TIP + fresh.len() as u64);
}

#[test]
fn carry_debt_is_bounded_at_eight_positions() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
    let cluster = Cluster::open(&db, config, None, None).unwrap();
    let mut leader = cluster.elect(config, 1).unwrap();

    let (first, second) = workload::bound(&leader).unwrap();
    let group_a = checked(leader.stage_intents(&first)).unwrap();
    let group_b = checked(leader.stage_intents(&second)).unwrap();
    let batch = checked(leader.order_intents(&[&group_a, &group_b])).unwrap();
    assert_eq!(batch.reused, vec![false; 8]);
    assert_eq!(leader.head().slot, 8);
    for state in cluster.closures().unwrap() {
        assert_eq!((state.durable.slot, state.debt), (0, 8), "{state:?}");
    }

    // The deferred window is full: a ninth position cannot join it.
    let ninth = workload::single(&leader, 301, 30).unwrap();
    let group_c = checked(leader.stage_intents(&[ninth])).unwrap();
    assert_eq!(leader.head().slot, 8);
    assert!(matches!(
        leader.order_intents(&[&group_c]),
        Err(Failure::Limit)
    ));
    assert_eq!(leader.head().slot, 8);
    for state in cluster.closures().unwrap() {
        assert_eq!((state.durable.slot, state.debt), (0, 8), "{state:?}");
    }

    // Nine positions across supplied groups are refused before any vote.
    assert!(matches!(
        leader.order_intents(&[&group_a, &group_b, &group_c]),
        Err(Failure::Limit)
    ));
    assert_eq!(leader.head().slot, 8);

    // A group above the eight-transaction cap never even stages.
    let over: Vec<_> = (0..9u64)
        .map(|i| workload::single(&leader, 400 + i, 40 + i as u8).unwrap())
        .collect();
    assert!(matches!(leader.stage_intents(&over), Err(Failure::Limit)));
    assert_eq!(leader.head().slot, 8);
    for state in cluster.closures().unwrap() {
        assert_eq!(state.durable.slot + state.debt, 8, "{state:?}");
    }
}
