use super::super::Mode;
use super::{create, normal, put, request};
use qoredb::{Condition, Conflict, TransactionStatus};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn case_predicates(path: &Path, mode: Mode) -> Value {
    let mut db = create(path, mode);
    let base0 = db.pin("main", None).unwrap();
    let seed = db
        .transact(
            &base0,
            &request(
                "seed/k",
                vec![Condition::Absent { entity: "k".into() }],
                vec![put("k", "one")],
            ),
        )
        .unwrap();
    assert_eq!((seed.position, seed.outcome.sequence), (1, Some(1)));
    assert_eq!(seed.outcome.status, TransactionStatus::Committed);
    assert_eq!(
        (seed.outcome.base, seed.outcome.checked_through),
        (Some(0), 0)
    );
    assert_eq!(seed.events.len(), 1);
    let id1 = seed.events[0].id;
    assert_eq!((id1.transaction, id1.ordinal), (1, 0));
    assert_eq!(
        (seed.events[0].predecessor, seed.events[0].prior_live),
        (None, None)
    );

    let base1 = db.pin("main", None).unwrap();
    let six = db
        .transact(
            &base1,
            &request(
                "six/predicates",
                vec![
                    Condition::Unchanged { entity: "k".into() },
                    Condition::Version {
                        entity: "k".into(),
                        version: id1,
                    },
                    Condition::Absent {
                        entity: "missing".into(),
                    },
                    Condition::Range {
                        start: "a".into(),
                        end: "z".into(),
                    },
                    Condition::Empty {
                        start: "e".into(),
                        end: "f".into(),
                    },
                    Condition::Head {},
                ],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(six.position, 2);
    assert_eq!(six.outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(
        (six.outcome.base, six.outcome.checked_through),
        (Some(1), 1)
    );
    assert_eq!((six.outcome.sequence, six.outcome.events), (None, 0));
    assert_eq!(six.outcome.conflict, None);
    assert_eq!(six.conditions.len(), 6);
    assert!(six.events.is_empty());

    let update = db
        .transact(
            &base1,
            &request(
                "update/k",
                vec![Condition::Version {
                    entity: "k".into(),
                    version: id1,
                }],
                vec![put("k", "two")],
            ),
        )
        .unwrap();
    assert_eq!((update.position, update.outcome.sequence), (3, Some(2)));
    assert_eq!(update.outcome.checked_through, 1);
    assert_eq!(update.events[0].predecessor, Some(id1));
    assert_eq!(update.events[0].prior_live, None);

    let stale = db
        .transact(
            &base1,
            &request(
                "stale/condition",
                vec![
                    Condition::Absent {
                        entity: "missing".into(),
                    },
                    Condition::Version {
                        entity: "k".into(),
                        version: id1,
                    },
                    Condition::Head {},
                ],
                vec![put("k", "stale"), put("extra", "never")],
            ),
        )
        .unwrap();
    assert_eq!(stale.position, 4);
    assert_eq!(stale.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (stale.outcome.base, stale.outcome.checked_through),
        (Some(1), 2)
    );
    assert_eq!(
        stale.outcome.conflict,
        Some(Conflict::Condition { index: 1 })
    );
    assert!(stale.outcome.sequence.is_none() && stale.events.is_empty());

    let head_stale = db
        .transact(
            &base1,
            &request("stale/head", vec![Condition::Head {}], vec![]),
        )
        .unwrap();
    assert_eq!(head_stale.position, 5);
    assert_eq!(head_stale.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (head_stale.outcome.base, head_stale.outcome.checked_through),
        (Some(1), 2)
    );
    assert_eq!(
        head_stale.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );

    let at2 = db.pin("main", None).unwrap();
    let bc = db
        .transact(
            &at2,
            &request("update/bc", vec![], vec![put("c", "c3"), put("b", "b3")]),
        )
        .unwrap();
    assert_eq!((bc.position, bc.outcome.sequence), (6, Some(3)));
    assert_eq!(
        (bc.events[0].entity.as_str(), bc.events[0].id.ordinal),
        ("c", 0)
    );
    assert_eq!(
        (bc.events[1].entity.as_str(), bc.events[1].id.ordinal),
        ("b", 1)
    );

    let write_order = db
        .transact(
            &at2,
            &request(
                "write/order",
                vec![],
                vec![put("fresh", "f"), put("c", "stale-c"), put("b", "stale-b")],
            ),
        )
        .unwrap();
    assert_eq!(write_order.position, 7);
    assert_eq!(write_order.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (
            write_order.outcome.base,
            write_order.outcome.checked_through
        ),
        (Some(2), 3)
    );
    assert_eq!(
        write_order.outcome.conflict,
        Some(Conflict::Write { index: 1 })
    );
    assert!(write_order.events.is_empty());

    let range_stale = db
        .transact(
            &at2,
            &request(
                "range/stale",
                vec![Condition::Range {
                    start: "a".into(),
                    end: "z".into(),
                }],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(range_stale.position, 8);
    assert_eq!(
        range_stale.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(range_stale.outcome.checked_through, 3);

    let at3 = db.pin("main", None).unwrap();
    let empty_live = db
        .transact(
            &at3,
            &request(
                "empty/live",
                vec![Condition::Empty {
                    start: "a".into(),
                    end: "z".into(),
                }],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(empty_live.position, 9);
    assert_eq!(empty_live.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        empty_live.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(
        (empty_live.outcome.base, empty_live.outcome.checked_through),
        (Some(3), 3)
    );

    let current = db.pin("main", None).unwrap();
    assert_eq!(
        db.get(&current, "k").unwrap().unwrap().operation.payload(),
        Some("two")
    );
    assert_eq!(
        db.get(&current, "b").unwrap().unwrap().operation.payload(),
        Some("b3")
    );
    assert_eq!(
        db.get(&current, "c").unwrap().unwrap().operation.payload(),
        Some("c3")
    );
    assert!(db.get(&current, "fresh").unwrap().is_none());
    assert!(db.get(&current, "extra").unwrap().is_none());

    json!({
        "decisions": [
            normal(&seed),
            normal(&six),
            normal(&update),
            normal(&stale),
            normal(&head_stale),
            normal(&bc),
            normal(&write_order),
            normal(&range_stale),
            normal(&empty_live),
        ]
    })
}
