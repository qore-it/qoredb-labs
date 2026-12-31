//! Darn-index semantics through Keel's public API, without format peeks.
#![forbid(unsafe_code)]

#[path = "darn_semantics/rollover.rs"]
mod rollover;

use qoredb::{
    Condition, Conflict, Mutation, Operation, TransactionRequest, TransactionStatus, VersionId,
};
use qoredb_reference::next::{
    BankWrite, Decision, Engine, Error, IndexLayout, Layout, Pin, Submission,
};
use std::path::Path;

fn create(root: &Path, layout: IndexLayout) -> Engine {
    let db = Engine::create_with_index(Layout::local(root), layout).unwrap();
    assert_eq!(db.index_layout(), layout);
    db
}

fn mutation(entity: &str, event_time: i64, operation: Operation) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(event_time),
        operation,
    }
}

fn put(entity: &str, payload: &str, event_time: i64) -> Mutation {
    mutation(
        entity,
        event_time,
        Operation::Put {
            payload: payload.into(),
        },
    )
}

fn delete(entity: &str, reason: &str, event_time: i64) -> Mutation {
    mutation(
        entity,
        event_time,
        Operation::Delete {
            reason: reason.into(),
        },
    )
}

fn restore(entity: &str, payload: &str, event_time: i64) -> Mutation {
    mutation(
        entity,
        event_time,
        Operation::Restore {
            payload: payload.into(),
        },
    )
}

fn request(id: &str, conditions: Vec<Condition>, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions,
        mutations,
    }
}

fn submit(base: &Pin, request: TransactionRequest) -> Submission {
    Submission {
        base: base.clone(),
        request,
    }
}

fn version(entity: &str, transaction: u64, ordinal: u16) -> Condition {
    Condition::Version {
        entity: entity.into(),
        version: VersionId {
            transaction,
            ordinal,
        },
    }
}

fn assert_conflict(decision: &Decision, conflict: Conflict) {
    assert_eq!(decision.outcome.status, TransactionStatus::Conflict);
    assert_eq!(decision.outcome.conflict, Some(conflict));
}

fn assert_range(db: &mut Engine, pin: &Pin, start: &str, end: &str, expected: &[&str]) {
    let mut names = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = db.range(pin, start, end, after.as_deref(), 2).unwrap();
        names.extend(page.items.iter().map(|item| item.entity.clone()));
        match page.next {
            Some(key) => after = Some(key),
            None => break,
        }
    }
    let expected: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
    assert_eq!(names, expected);
}

#[test]
fn bank_write_policy_follows_layout_and_resets_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("darn");
    let mut db = create(&root, IndexLayout::Darn);
    assert_eq!(db.bank_write(), BankWrite::Darn);
    for policy in [BankWrite::Whole, BankWrite::Compare, BankWrite::Darn] {
        db.set_bank_write(policy).unwrap();
        assert_eq!(db.bank_write(), policy);
    }
    db.set_bank_write(BankWrite::Compare).unwrap();
    drop(db);
    let db = Engine::open(&root).unwrap();
    assert_eq!(db.index_layout(), IndexLayout::Darn);
    assert_eq!(db.bank_write(), BankWrite::Darn);

    for (name, layout, allows_compare) in [
        ("loose", IndexLayout::Loose, false),
        ("compact", IndexLayout::Compact, false),
        ("paired", IndexLayout::Paired, true),
    ] {
        let root = dir.path().join(name);
        let mut db = create(&root, layout);
        assert_eq!(db.bank_write(), BankWrite::Whole);
        db.set_bank_write(BankWrite::Whole).unwrap();
        assert!(db.set_bank_write(BankWrite::Darn).is_err());
        assert_eq!(db.bank_write(), BankWrite::Whole);
        if allows_compare {
            db.set_bank_write(BankWrite::Compare).unwrap();
            assert_eq!(db.bank_write(), BankWrite::Compare);
            assert!(db.set_bank_write(BankWrite::Darn).is_err());
            assert_eq!(db.bank_write(), BankWrite::Compare);
        } else {
            assert!(db.set_bank_write(BankWrite::Compare).is_err());
            assert_eq!(db.bank_write(), BankWrite::Whole);
        }
        drop(db);
        let db = Engine::open(&root).unwrap();
        assert_eq!(db.index_layout(), layout);
        assert_eq!(db.bank_write(), BankWrite::Whole);
    }
}

#[test]
fn darn_group_conflicts_ranges_retries_fork_deletion_and_cold_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = create(&root, IndexLayout::Darn);
    let base = db.pin("main", None).unwrap();
    assert_eq!(base.sequence, 0);

    let first = submit(
        &base,
        request(
            "g/put",
            vec![Condition::Absent { entity: "a".into() }],
            vec![put("a", "one", 1), put("b", "two", 2)],
        ),
    );
    let rows = vec![
        first.clone(),
        submit(
            &base,
            request(
                "g/phantom",
                vec![Condition::Range {
                    start: "a".into(),
                    end: "c".into(),
                }],
                vec![put("c", "never", 3)],
            ),
        ),
        submit(
            &base,
            request("g/write", Vec::new(), vec![put("a", "wrong", 4)]),
        ),
        submit(
            &base,
            request(
                "g/read",
                vec![Condition::Absent { entity: "z".into() }],
                Vec::new(),
            ),
        ),
        submit(
            &base,
            request(
                "g/empty",
                vec![Condition::Empty {
                    start: "a".into(),
                    end: "c".into(),
                }],
                Vec::new(),
            ),
        ),
        submit(
            &base,
            request("g/head", vec![Condition::Head {}], Vec::new()),
        ),
        first.clone(),
        submit(
            &base,
            request("g/next", Vec::new(), vec![put("c", "three", 5)]),
        ),
    ];
    let mut ninth = rows.clone();
    ninth.push(submit(
        &base,
        request("g/ninth", Vec::new(), vec![put("ninth", "x", 6)]),
    ));
    assert!(matches!(db.transact_batch(&ninth), Err(Error::Limit(_))));

    let result = db.transact_batch(&rows).unwrap();
    assert_eq!(result.len(), 8);
    assert_eq!(result[0], result[6]);
    assert_eq!(result[0].position, 1);
    assert_eq!(result[0].outcome.sequence, Some(1));
    assert_eq!(result[0].events.len(), 2);
    assert_eq!(result[1].position, 2);
    assert_conflict(&result[1], Conflict::Condition { index: 0 });
    assert_eq!(result[2].position, 3);
    assert_conflict(&result[2], Conflict::Write { index: 0 });
    assert_eq!(result[3].position, 4);
    assert_eq!(result[3].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(result[3].outcome.sequence, None);
    assert_conflict(&result[4], Conflict::Condition { index: 0 });
    assert_conflict(&result[5], Conflict::Condition { index: 0 });
    assert_eq!(result[7].position, 7);
    assert_eq!(result[7].outcome.sequence, Some(2));

    let head = db.pin("main", None).unwrap();
    assert_eq!(head.sequence, 2);
    assert_range(&mut db, &head, "a", "c", &["a", "b"]);
    assert_range(&mut db, &head, "a", "d", &["a", "b", "c"]);

    let side = db.fork("side", &head).unwrap();
    assert_eq!((side.branch.as_str(), side.sequence), ("side", 2));
    assert!(matches!(db.fork("side", &head), Err(Error::Invalid(_))));
    let inherited = db.get(&side, "b").unwrap().unwrap();
    assert_eq!(inherited.operation.payload(), Some("two"));

    let delete_request = request(
        "g/delete",
        vec![version("b", 1, 1)],
        vec![delete("b", "gone", 7)],
    );
    let deleted = db.transact(&head, &delete_request).unwrap();
    assert_eq!(deleted.outcome.sequence, Some(3));
    let delete_id = deleted.events[0].id;
    let main_after_delete = db.pin("main", None).unwrap();
    let tombstone = db.get(&main_after_delete, "b").unwrap().unwrap();
    assert!(tombstone.operation.is_deleted());
    assert_eq!(
        tombstone.predecessor,
        Some(VersionId {
            transaction: 1,
            ordinal: 1
        })
    );
    assert_eq!(db.get(&main_after_delete, "z").unwrap(), None);
    assert_range(&mut db, &main_after_delete, "a", "d", &["a", "c"]);

    let side_delete = request(
        "s/delete-b",
        vec![version("b", 1, 1)],
        vec![delete("b", "side-gone", 8)],
    );
    let side_deleted = db.transact(&side, &side_delete).unwrap();
    assert_eq!(side_deleted.outcome.sequence, Some(3));
    let side_head = db.pin("side", None).unwrap();
    assert!(
        db.get(&side_head, "b")
            .unwrap()
            .unwrap()
            .operation
            .is_deleted()
    );

    let restore_request = request(
        "g/restore",
        vec![version("b", 3, 0)],
        vec![restore("b", "two-restored", 9)],
    );
    let restored = db.transact(&main_after_delete, &restore_request).unwrap();
    assert_eq!(restored.outcome.sequence, Some(4));
    let main_head = db.pin("main", None).unwrap();
    let live = db.get(&main_head, "b").unwrap().unwrap();
    assert_eq!(live.operation.payload(), Some("two-restored"));
    assert_eq!(live.predecessor, Some(delete_id));
    assert_range(&mut db, &main_head, "a", "d", &["a", "b", "c"]);
    assert_range(&mut db, &side_head, "a", "d", &["a", "c"]);

    let retry = db.transact(&head, &delete_request).unwrap();
    assert_eq!(retry, deleted);
    let mut changed_body = delete_request.clone();
    changed_body.mutations[0].event_time = Some(99);
    assert!(matches!(
        db.transact(&head, &changed_body),
        Err(Error::RequestConflict)
    ));
    let mut changed_conditions = delete_request.clone();
    changed_conditions.conditions.push(Condition::Head {});
    assert!(matches!(
        db.transact(&head, &changed_conditions),
        Err(Error::RequestConflict)
    ));
    let alt = db.pin("main", Some(1)).unwrap();
    assert!(matches!(
        db.transact(&alt, &delete_request),
        Err(Error::RequestConflict)
    ));

    let stale_request = request(
        "g/stale",
        vec![Condition::Absent { entity: "a".into() }],
        vec![put("never", "x", 10)],
    );
    let stale = db.transact(&base, &stale_request).unwrap();
    assert_conflict(&stale, Conflict::Condition { index: 0 });

    drop(db);
    let mut db = Engine::open(&root).unwrap();
    assert_eq!(db.index_layout(), IndexLayout::Darn);
    assert_eq!(db.bank_write(), BankWrite::Darn);
    let main_head = db.pin("main", None).unwrap();
    let side_head = db.pin("side", None).unwrap();
    assert_eq!((main_head.sequence, side_head.sequence), (4, 3));
    assert_eq!(
        db.get(&main_head, "b")
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("two-restored")
    );
    assert!(
        db.get(&side_head, "b")
            .unwrap()
            .unwrap()
            .operation
            .is_deleted()
    );
    assert_eq!(
        db.outcome("main", "g/put").unwrap(),
        Some(result[0].clone())
    );
    assert_eq!(
        db.outcome("main", "g/read").unwrap(),
        Some(result[3].clone())
    );
    assert_eq!(db.decision(result[3].position).unwrap(), result[3]);
    assert_eq!(db.transact(&head, &delete_request).unwrap(), deleted);
    assert!(matches!(
        db.transact(&alt, &delete_request),
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        db.transact(&base, &delete_request),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.transact(&base, &stale_request).unwrap(), stale);
    let mut changed_stale = stale_request;
    changed_stale.mutations[0].event_time = Some(42);
    assert!(matches!(
        db.transact(&base, &changed_stale),
        Err(Error::RequestConflict)
    ));
    let main_feed = db.feed(&main_head, 0, 16).unwrap();
    assert_eq!(
        main_feed
            .iter()
            .map(|d| d.outcome.sequence)
            .collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3), Some(4)]
    );
    let side_feed = db.feed(&side_head, 0, 16).unwrap();
    assert_eq!(
        side_feed
            .iter()
            .map(|d| (d.branch.as_str(), d.outcome.sequence))
            .collect::<Vec<_>>(),
        [("main", Some(1)), ("main", Some(2)), ("side", Some(3))]
    );
}

#[test]
fn darn_consumer_progress_and_stale_delivery_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = create(&root, IndexLayout::Darn);
    let base = db.pin("main", None).unwrap();
    assert_eq!(db.subscribe("consumer").unwrap().after, 0);

    let first_request = request(
        "c/put",
        vec![Condition::Absent { entity: "x".into() }],
        vec![put("x", "v1", 1)],
    );
    let first = db.transact(&base, &first_request).unwrap();
    assert_eq!(first.outcome.sequence, Some(1));
    let conflict_request = request(
        "c/absent",
        vec![Condition::Absent { entity: "x".into() }],
        vec![put("x", "never", 2)],
    );
    let conflict = db.transact(&base, &conflict_request).unwrap();
    assert_conflict(&conflict, Conflict::Condition { index: 0 });
    let current = db.pin("main", None).unwrap();
    let read_request = request("c/read", vec![Condition::Head {}], Vec::new());
    let read = db.transact(&current, &read_request).unwrap();
    assert_eq!(read.outcome.status, TransactionStatus::ReadOnly);

    let first_delivery = db.deliver("consumer", 1).unwrap();
    assert_eq!(first_delivery.items().len(), 1);
    assert_eq!(first_delivery.items()[0], first);
    assert_eq!(db.acknowledge(&first_delivery).unwrap().after, 1);
    let held = db.deliver("consumer", 2).unwrap();
    assert_eq!(held.items().len(), 2);
    assert_eq!(held.items()[0], conflict);
    assert_eq!(held.items()[1], read);
    assert_eq!(held.cursor().after, 3);

    let second_request = request("c/put2", Vec::new(), vec![put("x", "v2", 3)]);
    let second = db.transact(&current, &second_request).unwrap();
    assert_eq!(second.outcome.sequence, Some(2));

    drop(db);
    let mut db = Engine::open(&root).unwrap();
    assert_eq!(db.bank_write(), BankWrite::Darn);
    assert_eq!(db.subscribe("consumer").unwrap().after, 1);
    let redelivered = db.deliver("consumer", 2).unwrap();
    assert_eq!(redelivered.items(), held.items());
    assert_eq!(redelivered.cursor(), held.cursor());
    assert_eq!(db.acknowledge(&first_delivery).unwrap().after, 1);
    let acked = db.acknowledge(&held).unwrap();
    assert_eq!(acked.after, 3);
    assert_eq!(db.acknowledge(&held).unwrap(), acked);
    assert!(matches!(
        db.acknowledge(&first_delivery),
        Err(Error::Invalid(_))
    ));

    let next_delivery = db.deliver("consumer", 4).unwrap();
    assert_eq!(next_delivery.items().len(), 1);
    assert_eq!(next_delivery.items()[0], second);
    let advanced = db.acknowledge(&next_delivery).unwrap();
    assert_eq!(advanced.after, 4);
    assert!(db.deliver("consumer", 4).unwrap().items().is_empty());
    assert_eq!(db.subscribe("consumer").unwrap().after, 4);
}
