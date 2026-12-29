//! The circuit predicts; only the ordinary store decides and persists.
#[path = "verdict/model.rs"]
mod model;
#[path = "verdict/scenarios.rs"]
mod scenarios;
#[path = "verdict/support.rs"]
mod support;

use qoredb::{
    Conflict::{Condition, Write},
    Error, Operation, Store, StoreOptions,
    TransactionStatus::*,
};
use scenarios::*;
use std::collections::BTreeSet;
use support::run_case;

#[test]
fn a_missing_shipping_dependency_can_certify_the_wrong_checkout_locally() {
    use qoredb_goals::synthesis::verdict::check_proposal;
    let dir = tempfile::tempdir().unwrap();
    let mut case = four_case(&[1, 0, 2, 3]);
    case.batch.truncate(2);
    // Payment inserts a label into the range checkout observed empty.
    // None of the two transactions' write keys overlap.
    let run = run_case(&dir.path().join("complete"), &case);
    assert_eq!(run.outcome("four/payment").sequence, Some(2));
    assert_eq!(
        run.outcome("four/checkout").conflict,
        Some(Condition { index: 1 })
    );
    let store = Store::open(dir.path().join("complete"), StoreOptions::default()).unwrap();
    let facts = model::Facts::capture(&store, 1, 1, &model::collect_keys(&case.setup, &case.batch));
    let mut rows = model::lower(&facts, &case.batch);
    assert_eq!(rows[1].reads[1].prior, 1);
    assert!(check_proposal(&rows, 1, 0b11).unwrap().is_none());
    rows[1].reads[1].prior = 0;
    let false_positive = check_proposal(&rows, 1, 0b11).unwrap().unwrap();
    assert_eq!(false_positive[1].sequence, Some(3));
    assert_eq!(store.info().unwrap().head, 2);
    assert!(
        store
            .point(
                store.pin(None).unwrap(),
                "order/1",
                qoredb::Selector::Latest
            )
            .unwrap()
            .is_none()
    );
}

// Crossing reads are actual point and half-open range predicates, not edges
// supplied to the solver by the test. Each winner publishes three effects.
fn sliding_case(perturb: bool) -> model::BatchCase {
    use qoredb::{Condition, Mutation};
    let put = |entity: String| Mutation {
        entity,
        event_time: Some(1),
        operation: Operation::Put {
            payload: "ready".into(),
        },
    };
    let batch = (0..64)
        .map(|i| {
            let mut guards = Vec::new();
            if perturb && i % 7 == 2 {
                guards.push(Condition::Absent {
                    entity: "policy/hold".into(),
                });
            }
            let channel = if i % 2 == 1 {
                guards.push(Condition::Unchanged {
                    entity: format!("even/{:02}", i - 1),
                });
                "odd"
            } else {
                if i > 0 {
                    guards.push(Condition::Range {
                        start: format!("odd/{:02}", i / 2),
                        end: format!("odd/{i:02}"),
                    });
                }
                "even"
            };
            model::Tx::new(
                format!("sliding/{i}"),
                guards,
                vec![
                    put(format!("{channel}/{i:02}")),
                    put(format!("order/{i}")),
                    put(format!("audit/{i}")),
                ],
            )
        })
        .collect();
    model::BatchCase {
        setup: vec![vec![put("policy/hold".into())]],
        base: None,
        batch,
        fallback: false,
    }
}

#[test]
fn checkout_changes_three_application_views_or_none() {
    let dir = tempfile::tempdir().unwrap();
    let run = run_case(&dir.path().join("db"), &enterprise_case());
    let check = |name: &str, status, head, seq, events, reason| {
        let out = run.outcome(&format!("enterprise/{name}"));
        assert_eq!(
            (
                out.status,
                out.checked_through,
                out.sequence,
                out.events,
                out.conflict
            ),
            (status, head, seq, events, reason),
            "{name}"
        );
    };
    let first = Some(Condition { index: 0 });
    check("precheck", ReadOnly, 2, None, 0, None);
    check("checkout", Committed, 2, Some(3), 3, None);
    for id in ["existing-absent", "unchanged-conflict", "stale-version"] {
        check(id, Conflict, 3, None, 0, first);
    }
    check("ship-readonly", ReadOnly, 3, None, 0, None);
    check("ship-pack", Committed, 3, Some(4), 1, None);
    check("ship-empty-conflict", Conflict, 4, None, 0, first);
    check(
        "pay-capture",
        Conflict,
        4,
        None,
        0,
        Some(Write { index: 1 }),
    );
    check("conflict-order", Conflict, 4, None, 0, first);
    // The failed captures must not block a later write to the ledger.
    check("close", Committed, 4, Some(5), 2, None);
    check("head-conflict", Conflict, 5, None, 0, first);
}

#[test]
fn intervening_positions_do_not_invalidate_unrelated_observations() {
    let dir = tempfile::tempdir().unwrap();
    let run = run_case(&dir.path().join("db"), &stale_case());
    let point = run.outcome("stale/fresh-point");
    assert_eq!(
        (point.base, point.checked_through, point.sequence),
        (Some(2), 4, Some(5))
    );
    for id in ["range", "empty", "head", "unchanged"] {
        let out = run.outcome(&format!("stale/{id}"));
        assert_eq!(
            (out.checked_through, out.conflict),
            (5, Some(Condition { index: 0 }))
        );
    }
    assert_eq!(run.outcome("stale/fresh-range").sequence, Some(6));
    assert_eq!(run.outcome("stale/readonly").status, ReadOnly);
}

#[test]
fn all_orders_of_four_requests_match() {
    let dir = tempfile::tempdir().unwrap();
    let mut variants = BTreeSet::new();
    let orders = four_permutations();
    assert_eq!(orders.iter().collect::<BTreeSet<_>>().len(), 24);
    for (i, order) in orders.iter().enumerate() {
        let run = run_case(&dir.path().join(format!("db-{i}")), &four_case(order));
        for out in &run.outcomes {
            variants.insert(match (out.status, out.conflict) {
                (Committed, None) => "commit",
                (ReadOnly, None) => "read",
                (Conflict, Some(Condition { index: 0 })) => "condition0",
                (Conflict, Some(Condition { index: 1 })) => "condition1",
                (Conflict, Some(Write { index: 1 })) => "write1",
                other => panic!("unexpected outcome {other:?} for {order:?}"),
            });
        }
    }
    assert_eq!(variants.len(), 5);
}

#[test]
fn wide_midpoint_falls_back_without_changing_the_winners() {
    let dir = tempfile::tempdir().unwrap();
    let run = run_case(&dir.path().join("db"), &wide_case());
    assert_eq!(run.outcomes.len(), 64);
    for (i, out) in run.outcomes.iter().enumerate() {
        match i {
            0..=6 => assert_eq!((out.sequence, out.events), (Some(i as u64 + 1), 64)),
            32 => assert_eq!(out.conflict, Some(Condition { index: 1 })),
            33..=38 => assert_eq!(out.conflict, Some(Condition { index: 0 })),
            _ => assert_eq!((out.status, out.checked_through), (ReadOnly, 7)),
        }
    }
}

#[test]
fn sliding_ranges_are_realizable_as_ordinary_guarded_transactions() {
    let dir = tempfile::tempdir().unwrap();
    for perturb in [false, true] {
        let run = run_case(
            &dir.path().join(format!("sliding-{perturb}")),
            &sliding_case(perturb),
        );
        assert_eq!(run.outcomes.len(), 64);
        for (i, out) in run.outcomes.iter().enumerate() {
            if !perturb {
                assert_eq!(out.status, if i % 2 == 0 { Committed } else { Conflict });
            } else if i % 7 == 2 {
                assert_eq!(out.conflict, Some(Condition { index: 0 }));
            }
        }
    }
}

#[test]
fn old_conflict_cannot_be_reused_for_a_new_intent() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("db");
    let case = retry_case();
    let run = run_case(&db, &case);
    let original = run.outcome("retry/consumer");
    assert_eq!(original.conflict, Some(Condition { index: 0 }));
    let mut store = Store::open(&db, StoreOptions::default()).unwrap();
    let base = store.pin(Some(run.base)).unwrap();
    let request = &run.requests[1];
    let mut changed = request.clone();
    changed.mutations[0].operation = Operation::Put {
        payload: "other".into(),
    };
    assert!(matches!(
        store.transact(base, &changed),
        Err(Error::RequestConflict)
    ));
    let newer = store.pin(None).unwrap();
    assert!(matches!(
        store.transact(newer, request),
        Err(Error::RequestConflict)
    ));
    changed.request_id = "retry/separate".into();
    changed.conditions.clear();
    let new_result = store.transact(base, &changed).unwrap();
    assert_eq!(new_result.sequence, Some(3));
    drop(store);
    let mut store = Store::open(&db, StoreOptions::default()).unwrap();
    assert_eq!(store.transact(base, request).unwrap(), *original);
    assert_eq!(store.transact(base, &changed).unwrap(), new_result);
    assert_eq!(store.info().unwrap().head, 3);
    let audit = support::audit_totals(&store);
    assert_eq!(
        (
            audit.transactions,
            audit.events,
            audit.logical_payload_bytes
        ),
        (3, 4, 11)
    );
}
