use super::super::decide;
use super::*;

#[test]
fn condition_conflicts_stop_before_writes_and_keep_indexes() {
    let mut view = Fake::new([version(1, 0, "a"), version(3, 0, "b")]);
    let req = request(
        vec![
            Condition::Unchanged { entity: "a".into() },
            Condition::Range {
                start: "a".into(),
                end: "c".into(),
            },
        ],
        vec![put("b", "stale")],
    );
    let (result, versions) = decide(&mut view, cut(2), 3, &req).unwrap();
    assert_eq!(
        result,
        outcome(
            2,
            3,
            TransactionStatus::Conflict,
            Some(Conflict::Condition { index: 1 })
        )
    );
    assert!(versions.is_empty());
    assert_eq!(view.calls, vec!["latest:a", "range:a:c"]);

    let mut first_fails = Fake::new([version(1, 0, "a")]);
    let req = request(
        vec![
            Condition::Absent { entity: "a".into() },
            Condition::Range {
                start: "a".into(),
                end: "z".into(),
            },
        ],
        vec![put("new", "value")],
    );
    let (result, _) = decide(&mut first_fails, cut(1), 1, &req).unwrap();
    assert_eq!(result.conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(first_fails.calls, vec!["latest:a"]);
}

#[test]
fn conditions_evaluate_in_order_including_head() {
    let mut view = Fake::new([version(1, 0, "a")]);
    let req = request(vec![Condition::Head {}], vec![]);
    let (conflict, _) = decide(&mut view, cut(1), 2, &req).unwrap();
    assert_eq!(conflict.conflict, Some(Conflict::Condition { index: 0 }));
    let (read_only, versions) = decide(&mut view, cut(2), 2, &req).unwrap();
    assert_eq!(read_only, outcome(2, 2, TransactionStatus::ReadOnly, None));
    assert!(versions.is_empty());
}

#[test]
fn write_conflicts_report_first_changed_key_and_skip_later_lookups() {
    let mut view = Fake::new([
        version(1, 0, "a"),
        version(3, 0, "b"),
        version(1, 0, "c"),
        version(1, 0, "e"),
    ]);
    let req = request(
        vec![Condition::Unchanged { entity: "a".into() }],
        vec![put("c", "one"), put("b", "two"), put("e", "three")],
    );
    let (result, versions) = decide(&mut view, cut(2), 3, &req).unwrap();
    assert_eq!(
        result,
        outcome(
            2,
            3,
            TransactionStatus::Conflict,
            Some(Conflict::Write { index: 1 })
        )
    );
    assert!(versions.is_empty());
    assert_eq!(view.calls, vec!["latest:a", "latest:c", "latest:b"]);
}

#[test]
fn commit_constructs_exact_ids_and_lineage() {
    let live = version(2, 1, "a");
    let old_live = VersionId {
        transaction: 1,
        ordinal: 0,
    };
    let dead = tombstone(3, 0, "b", Some(old_live));
    let mut view = Fake::new([live.clone(), dead.clone()]);
    let req = request(
        vec![
            Condition::Unchanged { entity: "a".into() },
            Condition::Version {
                entity: "b".into(),
                version: dead.id,
            },
        ],
        vec![
            Mutation {
                entity: "a".into(),
                event_time: Some(21),
                operation: Operation::Put {
                    payload: "next".into(),
                },
            },
            Mutation {
                entity: "b".into(),
                event_time: None,
                operation: Operation::Delete {
                    reason: "again".into(),
                },
            },
            Mutation {
                entity: "c".into(),
                event_time: Some(5),
                operation: Operation::Put {
                    payload: "new".into(),
                },
            },
        ],
    );
    let (result, versions) = decide(&mut view, cut(5), 5, &req).unwrap();
    assert_eq!(
        result,
        TransactionOutcome {
            store_id: store(),
            request_id: "tx".into(),
            base: Some(5),
            checked_through: 5,
            status: TransactionStatus::Committed,
            sequence: Some(6),
            events: 3,
            conflict: None,
        }
    );
    assert_eq!(
        versions,
        vec![
            Version {
                id: VersionId {
                    transaction: 6,
                    ordinal: 0,
                },
                entity: "a".into(),
                event_time: Some(21),
                predecessor: Some(live.id),
                prior_live: None,
                operation: Operation::Put {
                    payload: "next".into(),
                },
            },
            Version {
                id: VersionId {
                    transaction: 6,
                    ordinal: 1,
                },
                entity: "b".into(),
                event_time: None,
                predecessor: Some(dead.id),
                prior_live: Some(old_live),
                operation: Operation::Delete {
                    reason: "again".into(),
                },
            },
            Version {
                id: VersionId {
                    transaction: 6,
                    ordinal: 2,
                },
                entity: "c".into(),
                event_time: Some(5),
                predecessor: None,
                prior_live: None,
                operation: Operation::Put {
                    payload: "new".into(),
                },
            },
        ]
    );
    assert!(!view.latest.contains_key("c"));
}

#[test]
fn tombstones_count_for_absent_and_range_but_guard_version_and_empty() {
    let dead = tombstone(
        2,
        0,
        "a",
        Some(VersionId {
            transaction: 1,
            ordinal: 0,
        }),
    );
    let live = version(1, 0, "m");
    let mut view = Fake::new([dead.clone(), live]);
    let req = request(
        vec![
            Condition::Version {
                entity: "a".into(),
                version: dead.id,
            },
            Condition::Unchanged { entity: "a".into() },
            Condition::Range {
                start: "a".into(),
                end: "b".into(),
            },
            Condition::Empty {
                start: "a".into(),
                end: "b".into(),
            },
        ],
        vec![],
    );
    let (result, _) = decide(&mut view, cut(2), 2, &req).unwrap();
    assert_eq!(result.status, TransactionStatus::ReadOnly);

    let absent = request(vec![Condition::Absent { entity: "a".into() }], vec![]);
    let (result, _) = decide(&mut view, cut(2), 2, &absent).unwrap();
    assert_eq!(result.conflict, Some(Conflict::Condition { index: 0 }));

    let empty = request(
        vec![Condition::Empty {
            start: "a".into(),
            end: "z".into(),
        }],
        vec![],
    );
    let (result, _) = decide(&mut view, cut(2), 2, &empty).unwrap();
    assert_eq!(result.conflict, Some(Conflict::Condition { index: 0 }));
}

#[test]
fn changed_tombstones_conflict_for_range_and_empty() {
    let dead = tombstone(
        3,
        0,
        "a",
        Some(VersionId {
            transaction: 1,
            ordinal: 0,
        }),
    );
    let mut view = Fake::new([dead]);
    for condition in [
        Condition::Range {
            start: "a".into(),
            end: "b".into(),
        },
        Condition::Empty {
            start: "a".into(),
            end: "b".into(),
        },
    ] {
        let req = request(vec![condition], vec![]);
        let (result, versions) = decide(&mut view, cut(2), 3, &req).unwrap();
        assert_eq!(result.conflict, Some(Conflict::Condition { index: 0 }));
        assert!(versions.is_empty());
    }
}

#[test]
fn restore_requires_a_tombstone_and_preserves_live_lineage() {
    let live = version(1, 0, "a");
    let old_live = VersionId {
        transaction: 1,
        ordinal: 1,
    };
    let dead = tombstone(2, 0, "b", Some(old_live));
    let deleted_absent = tombstone(2, 0, "d", None);
    let mut view = Fake::new([live.clone(), dead.clone(), deleted_absent.clone()]);

    let restore_live = request(
        vec![],
        vec![mutation(
            "a",
            Operation::Restore {
                payload: "no".into(),
            },
        )],
    );
    match decide(&mut view, cut(5), 5, &restore_live) {
        Err(Error::Invalid(message)) => {
            assert_eq!(message, "restore requires a currently deleted entity")
        }
        _ => panic!("expected invalid restore"),
    }
    let restore_missing = request(
        vec![],
        vec![mutation(
            "c",
            Operation::Restore {
                payload: "no".into(),
            },
        )],
    );
    assert!(matches!(
        decide(&mut view, cut(5), 5, &restore_missing),
        Err(Error::Invalid(_))
    ));

    let restore_dead = request(
        vec![],
        vec![mutation(
            "b",
            Operation::Restore {
                payload: "again".into(),
            },
        )],
    );
    let (result, versions) = decide(&mut view, cut(5), 5, &restore_dead).unwrap();
    assert_eq!(result.sequence, Some(6));
    assert_eq!(
        versions,
        [Version {
            id: VersionId {
                transaction: 6,
                ordinal: 0,
            },
            entity: "b".into(),
            event_time: Some(11),
            predecessor: Some(dead.id),
            prior_live: None,
            operation: Operation::Restore {
                payload: "again".into(),
            },
        }]
    );

    let restore_after_missing_delete = request(
        vec![],
        vec![mutation(
            "d",
            Operation::Restore {
                payload: "first".into(),
            },
        )],
    );
    let (_, versions) = decide(&mut view, cut(5), 5, &restore_after_missing_delete).unwrap();
    assert_eq!(versions[0].predecessor, Some(deleted_absent.id));
    assert_eq!(versions[0].prior_live, None);

    let delete_absent = request(
        vec![],
        vec![mutation(
            "c",
            Operation::Delete {
                reason: "missing".into(),
            },
        )],
    );
    let (_, versions) = decide(&mut view, cut(5), 5, &delete_absent).unwrap();
    assert_eq!(versions[0].predecessor, None);
    assert_eq!(versions[0].prior_live, None);
}

#[test]
fn write_conflict_is_not_replaced_by_restore_invalidity() {
    let mut view = Fake::new([version(1, 0, "a"), version(3, 0, "b")]);
    let req = request(
        vec![Condition::Unchanged { entity: "a".into() }],
        vec![
            put("b", "stale"),
            mutation(
                "c",
                Operation::Restore {
                    payload: "invalid".into(),
                },
            ),
        ],
    );
    let (result, _) = decide(&mut view, cut(2), 3, &req).unwrap();
    assert_eq!(result.conflict, Some(Conflict::Write { index: 0 }));
}

#[test]
fn range_examined_budget_is_shared_across_conditions_and_stops_at_1024() {
    let versions = (0..1025).map(|n| version(1, 0, &format!("a{n:04}")));
    let mut view = Fake::new(versions);
    let within = request(
        vec![Condition::Range {
            start: "a0000".into(),
            end: "a1024".into(),
        }],
        vec![],
    );
    let (result, _) = decide(&mut view, cut(1), 1, &within).unwrap();
    assert_eq!(result.status, TransactionStatus::ReadOnly);

    let one_over = request(
        vec![Condition::Range {
            start: "a0000".into(),
            end: "a1025".into(),
        }],
        vec![],
    );
    assert!(matches!(
        decide(&mut view, cut(1), 1, &one_over),
        Err(Error::Limit("transaction exceeds range validation budget"))
    ));

    let split = request(
        vec![
            Condition::Range {
                start: "a0000".into(),
                end: "a0600".into(),
            },
            Condition::Empty {
                start: "a0600".into(),
                end: "a1025".into(),
            },
        ],
        vec![],
    );
    assert!(matches!(
        decide(&mut view, cut(1), 1, &split),
        Err(Error::Limit("transaction exceeds range validation budget"))
    ));
}
