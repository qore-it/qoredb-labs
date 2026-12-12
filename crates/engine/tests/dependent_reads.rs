//! Finite address-prediction study. See docs/research/dependency-protocol.md.

#[path = "dependent_reads/policy.rs"]
mod policy;
#[path = "dependent_reads/protocol.rs"]
mod protocol;
#[path = "dependent_reads/screen.rs"]
mod screen;

use Side::{Left, Right};
use policy::{FIXED, Memory, Signals};
use protocol::{
    Barrier, Failure, Intent, Journal, Launch, Path, Plan, Scope, Side, Snapshot, Traffic, fetch,
};

const SCOPE: Scope = Scope {
    domain: 1,
    branch: 0,
    cut: 9,
    policy: 3,
};
const PATH: Path = Path {
    near: false,
    width: 2,
    directory: [1, 1],
};
const INTENT: Intent = Intent {
    id: 5,
    scope: SCOPE,
    amount: 12,
};

fn forwarding(launch: Launch) -> Plan {
    Plan {
        launch,
        forward: true,
    }
}

#[test]
fn every_guess_rechecks_only_the_actual_predicate() {
    for target in [Left, Right] {
        let actual = target as usize;
        for &launch in policy::actions(2) {
            for forward in [true, false] {
                for mask in 0..8 {
                    let mut at = Snapshot::new(SCOPE, target);
                    for (i, range) in at.ranges.iter_mut().enumerate() {
                        range.empty = mask & (1 << i) == 0;
                    }
                    at.ranges[1 - actual].covered = mask & 4 == 0;
                    let mut traffic = Traffic::default();
                    let plan = Plan { launch, forward };
                    let read = fetch(INTENT, plan, PATH, at, &mut traffic).unwrap();
                    let mut live = at;
                    live.ranges[1 - actual].revision += 1;
                    let mut journal = Journal::default();
                    let result = journal.finish(read, live, &mut traffic, Barrier::Ack);
                    if mask & (1 << actual) == 0 {
                        let receipt = result.unwrap();
                        assert_eq!(receipt.selected, target);
                        assert_eq!(journal.effects(receipt), [-12, 12]);
                    } else {
                        assert_eq!(result, Err(Failure::Occupied));
                        assert_eq!(journal.retry(INTENT), Ok(None));
                    }
                }
            }
        }
    }
}

#[test]
fn later_conflicts_and_coverage_gaps_never_publish() {
    for &launch in policy::actions(2) {
        let at = Snapshot::new(SCOPE, Right);
        for fault in 0..8 {
            let mut traffic = Traffic::default();
            let mut live = at;
            let mut source = at;
            if fault == 6 {
                source.ranges[1].covered = false;
            }
            let read = fetch(INTENT, forwarding(launch), PATH, source, &mut traffic).unwrap();
            let error = match fault {
                0 => {
                    live.target = Left;
                    Failure::Conflict
                }
                1 => {
                    live.pointer_revision += 1;
                    Failure::Conflict
                }
                2 => {
                    live.ranges[1].empty = false;
                    Failure::Conflict
                }
                3 => {
                    live.ranges[1].revision += 2;
                    Failure::Conflict
                }
                4 => {
                    live.ranges[1].owner += 1;
                    Failure::Conflict
                }
                5 => {
                    live.ranges[1].covered = false;
                    Failure::Coverage
                }
                6 => Failure::Coverage,
                _ => {
                    live.scope.policy += 1;
                    Failure::Scope
                }
            };
            let mut journal = Journal::default();
            assert_eq!(
                journal.finish(read, live, &mut traffic, Barrier::Ack),
                Err(error)
            );
            assert_eq!(journal, Journal::default());
        }
    }
}

#[test]
fn stale_owner_is_retried_at_the_same_cut_or_the_budget_refuses() {
    let mut moved = Snapshot::new(SCOPE, Right);
    moved.ranges[1].owner = 2;
    let mut trace = Traffic::default();
    let read = fetch(
        INTENT,
        forwarding(Launch::One(Right)),
        PATH,
        moved,
        &mut trace,
    )
    .unwrap();
    assert_eq!(trace.probes.len(), 2);
    assert_eq!((trace.probes[0].owner, trace.probes[1].owner), (1, 2));
    assert_eq!((trace.hops, trace.bytes(), trace.missed), (3, 384, true));
    let mut journal = Journal::default();
    let ack = journal
        .finish(read, moved, &mut trace, Barrier::Ack)
        .unwrap();
    assert_eq!(ack.selected, Right);
    let mut full = Traffic::default();
    assert!(matches!(
        fetch(INTENT, forwarding(Launch::Both), PATH, moved, &mut full),
        Err(Failure::Budget)
    ));
    assert_eq!(full.bytes(), 384);
    assert!(!full.validated);
    let narrow = Path { width: 1, ..PATH };
    let mut rejected = Traffic::default();
    assert!(matches!(
        fetch(
            INTENT,
            forwarding(Launch::Both),
            narrow,
            moved,
            &mut rejected
        ),
        Err(Failure::Budget)
    ));
    assert!(rejected.probes.is_empty());
}

#[test]
fn no_speculation_or_prediction_history_crosses_a_private_boundary() {
    let fork = Scope { branch: 1, ..SCOPE };
    let private = Intent {
        scope: fork,
        ..INTENT
    };
    let at = Snapshot::new(fork, Right);
    let mut memory = Memory::default();
    let mut journal = Journal::default();
    let mut trace = Traffic::default();
    let read = fetch(private, forwarding(Launch::Wait), PATH, at, &mut trace).unwrap();
    assert_eq!(trace.probes.len(), 1);
    assert_eq!((trace.probes[0].side, trace.probes[0].start), (Right, 1));
    let ack = journal.finish(read, at, &mut trace, Barrier::Ack).unwrap();
    memory.observe(fork, Left, ack);
    assert!(memory.prior(fork));
    for scope in [
        SCOPE,
        Scope { domain: 2, ..fork },
        Scope { policy: 4, ..fork },
        Scope { cut: 8, ..fork },
    ] {
        assert!(!memory.prior(scope));
        let mut blocked = Traffic::default();
        let other = Intent { scope, ..private };
        assert!(matches!(
            fetch(other, forwarding(Launch::Wait), PATH, at, &mut blocked),
            Err(Failure::Scope)
        ));
        assert!(blocked.probes.is_empty());
    }
    let signals = Signals {
        cue: Left,
        previous: true,
        declared: None,
        slots: 0,
    };
    for policy in FIXED.into_iter().chain(policy::tables(2)) {
        assert_eq!(policy.plan(signals).launch, Launch::Wait);
    }
    for launch in [Launch::One(Left), Launch::One(Right), Launch::Both] {
        let mut blocked = Traffic::default();
        assert!(matches!(
            fetch(private, forwarding(launch), PATH, at, &mut blocked),
            Err(Failure::Scope)
        ));
        assert!(blocked.probes.is_empty());
    }
}

#[test]
fn a_lost_ack_is_resolved_from_one_complete_durable_outcome() {
    let at = Snapshot::new(SCOPE, Right);
    let plan = forwarding(Launch::One(Left));
    for barrier in [Barrier::Before, Barrier::After] {
        let mut journal = Journal::default();
        let mut trace = Traffic::default();
        let read = fetch(INTENT, plan, PATH, at, &mut trace).unwrap();
        assert_eq!(
            journal.finish(read, at, &mut trace, barrier),
            Err(Failure::Unknown)
        );
        let mut reopened = journal.clone();
        let prior = reopened.retry(INTENT).unwrap();
        assert_eq!(prior.is_some(), barrier == Barrier::After);
        let mut retry = Traffic::default();
        let read = fetch(INTENT, plan, PATH, at, &mut retry).unwrap();
        let mut live = at;
        if prior.is_some() {
            live.ranges[1].empty = false;
            live.ranges[1].revision += 1;
        }
        let ack = reopened
            .finish(read, live, &mut retry, Barrier::Ack)
            .unwrap();
        assert_eq!(ack.position, 1);
        assert_eq!(reopened.effects(ack), [-12, 12]);
        assert_eq!(reopened.retry(INTENT), Ok(Some(ack)));
        if prior.is_some() {
            assert_eq!(reopened, journal);
        }
        let changed = Intent {
            amount: 15,
            ..INTENT
        };
        assert_eq!(reopened.retry(changed), Err(Failure::Mismatch));
    }
}
