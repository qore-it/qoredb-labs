//! Paired-index semantics through Keel's public API, without format peeks.
#![forbid(unsafe_code)]

use qoredb::{
    Condition, Conflict, Mutation, Operation, TransactionRequest, TransactionStatus, VersionId,
};
use qoredb_reference::next::{Decision, Engine, Error, IndexLayout, Layout, Pin, Submission};
use std::path::Path;

fn paired(root: &Path) -> Engine {
    let db = Engine::create_with_index(Layout::local(root), IndexLayout::Paired).unwrap();
    assert_eq!(db.index_layout(), IndexLayout::Paired);
    db
}

fn reopen(root: &Path) -> Engine {
    let db = Engine::open(root).unwrap();
    assert_eq!(db.index_layout(), IndexLayout::Paired);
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

fn version(entity: &str, version: VersionId) -> Condition {
    Condition::Version {
        entity: entity.into(),
        version,
    }
}

fn assert_conflict(decision: &Decision, conflict: Conflict) {
    assert_eq!(decision.outcome.status, TransactionStatus::Conflict);
    assert_eq!(decision.outcome.conflict, Some(conflict));
}

fn assert_changed_intent(db: &mut Engine, base: &Pin, request: &TransactionRequest) {
    assert!(matches!(
        db.transact(base, request),
        Err(Error::RequestConflict)
    ));
}

fn assert_retry(db: &mut Engine, base: &Pin, request: &TransactionRequest, expected: &Decision) {
    assert_eq!(&db.transact(base, request).unwrap(), expected);
}

fn grow_groups(db: &mut Engine, start: u64, end: u64) {
    for group in start..end {
        let base = db.pin("main", None).unwrap();
        let rows: Vec<_> = (0..3u64)
            .map(|j| {
                let n = group * 3 + j;
                let entity = format!("grow/{n:05}");
                submit(
                    &base,
                    request(
                        &format!("grow/{group:03}/{j}"),
                        vec![Condition::Absent {
                            entity: entity.clone(),
                        }],
                        vec![put(&entity, "v", n as i64)],
                    ),
                )
            })
            .collect();
        let got = db.transact_batch(&rows).unwrap();
        for (j, row) in got.iter().enumerate() {
            let n = group * 3 + j as u64;
            assert_eq!(row.outcome.status, TransactionStatus::Committed);
            assert_eq!(row.outcome.sequence, Some(4 + n));
            assert_eq!(row.events.len(), 1);
        }
    }
}

#[test]
fn paired_group_admission_phantom_conflicts_read_only_and_intent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = paired(&root);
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
            request("g/head", vec![Condition::Head {}], Vec::new()),
        ),
        first.clone(),
        submit(
            &base,
            request("g/next", Vec::new(), vec![put("c", "three", 5)]),
        ),
        submit(
            &base,
            request("g/last", Vec::new(), vec![put("d", "four", 6)]),
        ),
    ];
    let read_request = rows[3].request.clone();

    let mut ninth = rows.clone();
    ninth.push(submit(
        &base,
        request("g/ninth", Vec::new(), vec![put("ninth", "x", 7)]),
    ));
    assert!(matches!(db.transact_batch(&ninth), Err(Error::Limit(_))));

    let mut invalid = rows.clone();
    invalid[7].request.mutations[0].entity.clear();
    assert!(matches!(
        db.transact_batch(&invalid),
        Err(Error::Invalid(_))
    ));

    let mut duplicate = rows.clone();
    duplicate[7] = first.clone();
    duplicate[7].request.mutations.pop();
    assert!(matches!(
        db.transact_batch(&duplicate),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.pin("main", None).unwrap(), base);
    assert!(db.replay(db.beginning().unwrap(), 16).unwrap().is_empty());
    assert!(db.outcome("main", "g/put").unwrap().is_none());

    let result = db.transact_batch(&rows).unwrap();
    assert_eq!(result.len(), 8);
    assert_eq!(result[0], result[5]);
    assert_eq!(result[0].position, 1);
    assert_eq!(result[0].outcome.status, TransactionStatus::Committed);
    assert_eq!(result[0].outcome.sequence, Some(1));
    assert_eq!(result[0].events.len(), 2);
    assert_eq!(result[1].position, 2);
    assert_conflict(&result[1], Conflict::Condition { index: 0 });
    assert_eq!(result[2].position, 3);
    assert_conflict(&result[2], Conflict::Write { index: 0 });
    assert_eq!(result[3].position, 4);
    assert_eq!(result[3].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(result[3].outcome.sequence, None);
    assert_eq!(result[3].outcome.events, 0);
    assert_eq!(result[4].position, 5);
    assert_conflict(&result[4], Conflict::Condition { index: 0 });
    assert_eq!(result[6].position, 6);
    assert_eq!(result[6].outcome.sequence, Some(2));
    assert_eq!(result[7].position, 7);
    assert_eq!(result[7].outcome.sequence, Some(3));

    let head = db.pin("main", None).unwrap();
    assert_eq!(head.sequence, 3);
    let feed = db.feed(&head, 0, 16).unwrap();
    assert_eq!(
        feed.iter().map(|d| d.outcome.sequence).collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3)]
    );

    let stale_request = request(
        "stale/absent",
        vec![Condition::Absent { entity: "a".into() }],
        vec![put("never", "x", 10)],
    );
    let stale = db.transact(&base, &stale_request).unwrap();
    assert_eq!(stale.position, 8);
    assert_conflict(&stale, Conflict::Condition { index: 0 });
    assert_retry(&mut db, &base, &stale_request, &stale);

    let stale_range_request = request(
        "stale/range",
        vec![Condition::Range {
            start: "a".into(),
            end: "b".into(),
        }],
        vec![put("never2", "x", 11)],
    );
    let stale_range = db.transact(&base, &stale_range_request).unwrap();
    assert_eq!(stale_range.position, 9);
    assert_conflict(&stale_range, Conflict::Condition { index: 0 });
    assert_retry(&mut db, &base, &stale_range_request, &stale_range);

    let stale_write_request = request("stale/write", Vec::new(), vec![put("a", "again", 12)]);
    let stale_write = db.transact(&base, &stale_write_request).unwrap();
    assert_eq!(stale_write.position, 10);
    assert_conflict(&stale_write, Conflict::Write { index: 0 });
    assert_retry(&mut db, &base, &stale_write_request, &stale_write);

    assert_eq!(db.pin("main", None).unwrap().sequence, 3);
    assert_eq!(db.feed(&head, 0, 16).unwrap().len(), 3);

    let mut changed = stale_request.clone();
    changed.mutations[0].event_time = Some(99);
    assert_changed_intent(&mut db, &base, &changed);
    let mut changed_conditions = stale_request.clone();
    changed_conditions.conditions.push(Condition::Head {});
    assert_changed_intent(&mut db, &base, &changed_conditions);
    let alt = db.pin("main", Some(1)).unwrap();
    assert_changed_intent(&mut db, &alt, &stale_request);
    assert_eq!(db.outcome("main", "missing/request").unwrap(), None);

    let current = db.pin("main", None).unwrap();
    let phantom_group = vec![
        submit(
            &current,
            request("phantom/a", Vec::new(), vec![put("p/x", "v1", 20)]),
        ),
        submit(
            &current,
            request(
                "phantom/b",
                vec![Condition::Empty {
                    start: "p/".into(),
                    end: "q".into(),
                }],
                Vec::new(),
            ),
        ),
    ];
    let phantom = db.transact_batch(&phantom_group).unwrap();
    assert_eq!(phantom[0].outcome.sequence, Some(4));
    assert_conflict(&phantom[1], Conflict::Condition { index: 0 });

    let store_id = current.store_id;
    drop(db);
    let mut db = reopen(&root);
    let main = db.pin("main", None).unwrap();
    assert_eq!((main.store_id, main.sequence), (store_id, 4));
    assert_eq!(db.outcome("main", "g/put").unwrap().unwrap(), result[0]);
    assert_eq!(db.decision(result[3].position).unwrap(), result[3]);
    assert_eq!(db.outcome("main", "missing/request").unwrap(), None);
    assert_retry(&mut db, &base, &stale_request, &stale);
    assert_retry(&mut db, &base, &stale_range_request, &stale_range);
    assert_retry(&mut db, &base, &stale_write_request, &stale_write);
    assert_retry(&mut db, &base, &read_request, &result[3]);
    let mut changed_read = read_request;
    changed_read.conditions.push(Condition::Head {});
    assert_changed_intent(&mut db, &base, &changed_read);
    assert_changed_intent(&mut db, &base, &changed);
    assert_eq!(
        db.outcome("main", "phantom/a").unwrap(),
        Some(phantom[0].clone())
    );
    assert_eq!(db.decision(phantom[1].position).unwrap(), phantom[1]);
    assert_eq!(db.get(&base, "a").unwrap(), None);
    let at_one = db.pin("main", Some(1)).unwrap();
    let a = db.get(&at_one, "a").unwrap().unwrap();
    assert_eq!(a.operation.payload(), Some("one"));
    assert_eq!(a.id.transaction, 1);
}

#[test]
fn paired_delete_restore_and_subscriber_ack_across_restarts_and_growth() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = paired(&root);
    let genesis = db.pin("main", None).unwrap();
    assert_eq!(db.subscribe("consumer").unwrap().after, 0);

    let put_request = request(
        "life/put",
        vec![Condition::Absent { entity: "x".into() }],
        vec![put("x", "v1", 1)],
    );
    let put_decision = db.transact(&genesis, &put_request).unwrap();
    assert_eq!(put_decision.outcome.sequence, Some(1));
    let put_id = put_decision.events[0].id;
    assert_eq!(put_id.transaction, 1);
    assert_eq!(put_id.ordinal, 0);

    let pin1 = db.pin("main", None).unwrap();
    let delete_request = request(
        "life/delete",
        vec![version("x", put_id)],
        vec![delete("x", "gone", 2)],
    );
    let delete_decision = db.transact(&pin1, &delete_request).unwrap();
    assert_eq!(delete_decision.outcome.sequence, Some(2));
    let delete_id = delete_decision.events[0].id;
    let pin2 = db.pin("main", None).unwrap();
    assert_eq!(pin2.sequence, 2);

    let restore_request = request(
        "life/restore",
        vec![version("x", delete_id)],
        vec![restore("x", "v2", 3)],
    );
    let restore_decision = db.transact(&pin2, &restore_request).unwrap();
    assert_eq!(restore_decision.outcome.sequence, Some(3));
    let restore_id = restore_decision.events[0].id;
    let pin3 = db.pin("main", None).unwrap();
    assert_eq!(pin3.sequence, 3);

    let restore_live = request(
        "life/restore-live",
        vec![version("x", restore_id)],
        vec![restore("x", "v3", 4)],
    );
    assert!(matches!(
        db.transact(&pin3, &restore_live),
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.pin("main", None).unwrap(), pin3);

    assert_eq!(db.get(&genesis, "x").unwrap(), None);
    let old = db.get(&pin1, "x").unwrap().unwrap();
    assert_eq!(old.id, put_id);
    assert_eq!(old.operation.payload(), Some("v1"));
    let deleted = db.get(&pin2, "x").unwrap().unwrap();
    assert!(deleted.operation.is_deleted());
    assert_eq!(deleted.predecessor, Some(put_id));
    assert_eq!(deleted.prior_live, Some(put_id));
    let restored = db.get(&pin3, "x").unwrap().unwrap();
    assert_eq!(restored.operation.payload(), Some("v2"));
    assert_eq!(restored.predecessor, Some(delete_id));
    assert_eq!(restored.prior_live, None);

    let first = db.deliver("consumer", 1).unwrap();
    assert_eq!(first.items().len(), 1);
    assert_eq!(first.items()[0], put_decision);
    assert_eq!(db.acknowledge(&first).unwrap().after, 1);
    let held = db.deliver("consumer", 2).unwrap();
    assert_eq!(held.items().len(), 2);
    assert_eq!(held.cursor().after, 3);

    let growth_base = db.pin("main", None).unwrap();
    grow_groups(&mut db, 0, 64);
    drop(db);
    db = reopen(&root);
    let resumed = db.subscribe("consumer").unwrap();
    assert_eq!(resumed.after, 1);
    let redelivered = db.deliver("consumer", 2).unwrap();
    assert_eq!(redelivered.items(), held.items());
    assert_eq!(redelivered.cursor(), held.cursor());
    let acked = db.acknowledge(&held).unwrap();
    assert_eq!(acked.after, 3);
    assert_eq!(db.acknowledge(&held).unwrap(), acked);
    assert_eq!(db.outcome("main", "life/put").unwrap(), Some(put_decision));

    grow_groups(&mut db, 64, 128);
    let pending = db.deliver("consumer", 7).unwrap();
    assert_eq!(pending.items().len(), 7);
    assert_eq!(pending.cursor().after, 10);
    drop(db);
    db = reopen(&root);
    assert_eq!(db.subscribe("consumer").unwrap().after, 3);
    let again = db.deliver("consumer", 7).unwrap();
    assert_eq!(again.items(), pending.items());
    assert_eq!(again.cursor(), pending.cursor());
    let advanced = db.acknowledge(&pending).unwrap();
    assert_eq!(advanced.after, 10);

    grow_groups(&mut db, 128, 200);
    drop(db);
    db = reopen(&root);
    let mut cursor = db.subscribe("consumer").unwrap();
    assert_eq!(cursor.after, 10);
    let mut next_position = cursor.after + 1;
    let mut delivered = 0u64;
    let mut pages = 0;
    for limit in [1usize, 7, 2, 31].into_iter().cycle() {
        let delivery = db.deliver("consumer", limit).unwrap();
        if delivery.items().is_empty() {
            break;
        }
        assert!(delivery.items().len() <= limit);
        assert_eq!(delivery.items()[0].position, next_position);
        for (offset, decision) in delivery.items().iter().enumerate() {
            assert_eq!(decision.position, next_position + offset as u64);
        }
        let count = delivery.items().len() as u64;
        let acked = db.acknowledge(&delivery).unwrap();
        assert_eq!(acked.after, cursor.after + count);
        cursor = acked;
        next_position += count;
        delivered += count;
        pages += 1;
        assert!(pages <= 300);
    }
    assert_eq!(delivered, 593);
    assert_eq!(cursor.after, 603);
    assert!(db.deliver("consumer", 4).unwrap().items().is_empty());

    let growth_request = request(
        "grow/000/0",
        vec![Condition::Absent {
            entity: "grow/00000".into(),
        }],
        vec![put("grow/00000", "v", 0)],
    );
    let original_growth = db.transact(&growth_base, &growth_request).unwrap();
    assert_eq!(original_growth.outcome.status, TransactionStatus::Committed);
    assert_retry(&mut db, &growth_base, &growth_request, &original_growth);
    let mut changed_growth = growth_request;
    changed_growth.mutations[0].event_time = Some(42);
    assert_changed_intent(&mut db, &growth_base, &changed_growth);

    let stale_request = request(
        "grow/stale",
        vec![Condition::Absent { entity: "x".into() }],
        vec![put("never", "x", 999)],
    );
    let stale = db.transact(&genesis, &stale_request).unwrap();
    assert_conflict(&stale, Conflict::Condition { index: 0 });
    assert_retry(&mut db, &genesis, &stale_request, &stale);
    let mut changed_stale = stale_request;
    changed_stale.mutations[0].operation = Operation::Put {
        payload: "other".into(),
    };
    assert_changed_intent(&mut db, &genesis, &changed_stale);
    assert_eq!(db.outcome("main", "never issued").unwrap(), None);

    let old = db.get(&pin1, "x").unwrap().unwrap();
    assert_eq!((old.id, old.operation.payload()), (put_id, Some("v1")));
    let deleted = db.get(&pin2, "x").unwrap().unwrap();
    assert!(deleted.operation.is_deleted());
    assert_eq!(deleted.prior_live, Some(put_id));
    let restored = db.get(&pin3, "x").unwrap().unwrap();
    assert_eq!(restored.operation.payload(), Some("v2"));
    assert_eq!(restored.predecessor, Some(delete_id));
}
