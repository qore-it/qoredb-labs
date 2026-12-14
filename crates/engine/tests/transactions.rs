use qoredb::{
    CommitRequest, Condition, Conflict, Cut, Error, Mutation, Operation, PageLimits, SearchOptions,
    Selector, Store, StoreOptions, TransactionRequest, TransactionStatus, VersionId,
};

fn new_store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
    (tmp, store)
}

fn put(key: &str, value: &str) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(1),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

fn delete(key: &str) -> Mutation {
    Mutation {
        operation: Operation::Delete {
            reason: "removed".into(),
        },
        ..put(key, "")
    }
}

fn publish(db: &mut Store, mutations: Vec<Mutation>) -> Cut {
    let id = format!("ordinary/{}", db.info().unwrap().head);
    db.commit(&CommitRequest {
        request_id: id,
        mutations,
    })
    .unwrap();
    db.pin(None).unwrap()
}

#[test]
fn dynamic_read_sets_reject_write_skew_in_either_order() {
    for (a, b) in [("alice", "bob"), ("bob", "alice")] {
        let (_dir, mut db) = new_store();
        db.index_text(None).unwrap();
        let cut = publish(&mut db, vec![put(a, "on"), put(b, "on")]);
        let leave = |who: &str, another: &str| {
            let mut tx = db.begin_transaction(format!("leave/{who}")).unwrap();
            let colleague = tx.point(&db, another, Selector::Latest).unwrap().unwrap();
            if colleague.operation.payload() == Some("on") {
                tx.write(put(who, "off")).unwrap();
            }
            tx
        };
        let one = leave(a, b);
        let two = leave(b, a);
        assert_eq!(one.base(), two.base());
        let first = one.commit(&mut db).unwrap();
        let second = two.commit(&mut db).unwrap();
        assert_eq!(first.status, TransactionStatus::Committed);
        assert_eq!(second.status, TransactionStatus::Conflict);
        assert_eq!(second.conflict, Some(Conflict::Condition { index: 0 }));
        assert_eq!(second.checked_through, first.sequence.unwrap());
        let now = db.pin(None).unwrap();
        assert_eq!(
            db.search(now, "on", &SearchOptions::default())
                .unwrap()
                .items[0]
                .version
                .entity,
            b
        );
        assert_eq!(
            db.search(cut, "on", &SearchOptions::default())
                .unwrap()
                .total_hits,
            2
        );
        assert_eq!(
            db.feed(now, cut.sequence, PageLimits::default())
                .unwrap()
                .items
                .len(),
            1
        );
        assert_eq!(two.commit(&mut db).unwrap(), second);
    }
}

#[test]
fn disjoint_updates_pass_but_empty_range_inserts_and_deletes_do_not() {
    let (_dir, mut db) = new_store();
    publish(&mut db, vec![put("a", "before"), put("c", "outside")]);
    let mut one = db.begin_transaction("one").unwrap();
    let mut two = db.begin_transaction("two").unwrap();
    assert!(one.range(&db, "b", "c").unwrap().is_empty());
    let rows = two.range(&db, "a", "b").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].entity, "a");
    publish(&mut db, vec![put("b", "appears"), put("c", "boundary")]);
    publish(&mut db, vec![delete("b")]);
    one.write(put("r", "should not appear")).unwrap();
    two.write(put("s", "ok")).unwrap();
    assert_eq!(
        one.commit(&mut db).unwrap().status,
        TransactionStatus::Conflict
    );
    assert_eq!(
        two.commit(&mut db).unwrap().status,
        TransactionStatus::Committed
    );
    let mut empty = db.begin_transaction("empty").unwrap();
    empty
        .require(Condition::Empty {
            start: "b".into(),
            end: "c".into(),
        })
        .unwrap();
    assert_eq!(
        empty.commit(&mut db).unwrap().status,
        TransactionStatus::ReadOnly
    );
    let mut never = db.begin_transaction("never").unwrap();
    never
        .require(Condition::Absent { entity: "b".into() })
        .unwrap();
    assert_eq!(
        never.commit(&mut db).unwrap().status,
        TransactionStatus::Conflict
    );
    let now = db.pin(None).unwrap();
    assert!(db.point(now, "r", Selector::Latest).unwrap().is_none());
    assert_eq!(db.info().unwrap().head, 4);
}

#[test]
fn negative_reads_and_write_keys_are_protected_without_declared_guards() {
    let (_dir, mut db) = new_store();
    let mut reader = db.begin_transaction("negative").unwrap();
    assert!(
        reader
            .point(&db, "unique", Selector::Latest)
            .unwrap()
            .is_none()
    );
    let mut writer = db.begin_transaction("batch").unwrap();
    writer.write(put("another", "must not leak")).unwrap();
    writer.write(put("unique", "duplicate")).unwrap();
    assert!(writer.point(&db, "unique", Selector::Latest).is_err());
    let cut = publish(&mut db, vec![put("unique", "first")]);
    assert_eq!(
        reader.commit(&mut db).unwrap().conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(
        writer.commit(&mut db).unwrap().conflict,
        Some(Conflict::Write { index: 1 })
    );
    assert_eq!(db.pin(None).unwrap(), cut);
    assert!(
        db.point(cut, "another", Selector::Latest)
            .unwrap()
            .is_none()
    );
}

#[test]
fn rank_reads_are_fenced_by_nonmatching_changes() {
    let (_dir, mut db) = new_store();
    db.index_text(None).unwrap();
    publish(&mut db, vec![put("a", "match")]);
    let mut tx = db.begin_transaction("rank").unwrap();
    let ranked = tx.search(&db, "match", &SearchOptions::default()).unwrap();
    assert_eq!(ranked.total_hits, 1);
    tx.write(put("digest", "top result")).unwrap();
    publish(&mut db, vec![put("new", "nothing in common")]);
    assert_eq!(
        tx.commit(&mut db).unwrap().status,
        TransactionStatus::Conflict
    );
}

#[test]
fn guarded_and_ordinary_ids_share_one_durable_namespace() {
    let (tmp, mut db) = new_store();
    let empty = db.pin(None).unwrap();
    let mut request = TransactionRequest {
        request_id: "t".into(),
        conditions: vec![Condition::Absent {
            entity: "target".into(),
        }],
        mutations: vec![put("target", "first"), put("sibling", "another")],
    };
    let decision = db.transact(empty, &request).unwrap();
    assert_eq!(decision.sequence, Some(1));
    assert_eq!(decision.events, 2);
    let next = publish(&mut db, vec![delete("target")]);
    let mut no_writes = request.clone();
    no_writes.request_id = "no".into();
    no_writes.mutations.clear();
    let conflict = db.transact(next, &no_writes).unwrap();
    assert_eq!(conflict.status, TransactionStatus::Conflict);
    let mut read = db.begin_transaction("read").unwrap();
    read.require(Condition::Head {}).unwrap();
    let observed = read.commit(&mut db).unwrap();
    publish(&mut db, vec![put("target", "later")]);
    drop(db);
    let mut db = Store::open(tmp.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(db.transact(empty, &request).unwrap(), decision);
    assert_eq!(db.transact(next, &no_writes).unwrap(), conflict);
    assert_eq!(read.commit(&mut db).unwrap(), observed);
    for expected in [&decision, &conflict, &observed] {
        assert_eq!(
            db.outcome(&expected.request_id).unwrap().as_ref(),
            Some(expected)
        );
        let original = CommitRequest {
            request_id: expected.request_id.clone(),
            mutations: request.mutations.clone(),
        };
        assert!(matches!(db.commit(&original), Err(Error::RequestConflict)));
    }
    assert_eq!(db.outcome("ordinary/1").unwrap().unwrap().base, None);
    assert!(db.outcome("unknown").unwrap().is_none());
    assert!(matches!(
        db.transact(next, &request),
        Err(Error::RequestConflict)
    ));
    request.conditions.clear();
    assert!(matches!(
        db.transact(empty, &request),
        Err(Error::RequestConflict)
    ));
    request.request_id = "ordinary/1".into();
    request.mutations = vec![delete("target")];
    assert!(matches!(
        db.transact(empty, &request),
        Err(Error::RequestConflict)
    ));
    let end = db.pin(None).unwrap();
    assert_eq!(
        db.audit_page(end, 0, PageLimits::default()).unwrap().events,
        4
    );
}

#[test]
fn changing_one_field_cannot_turn_a_refusal_into_a_write() {
    let (_dir, mut db) = new_store();
    let zero = db.pin(None).unwrap();
    let mut tx = db.begin_transaction("refused").unwrap();
    tx.require(Condition::Version {
        entity: "a".into(),
        version: VersionId {
            transaction: 1,
            ordinal: 0,
        },
    })
    .unwrap();
    tx.write(put("b", "pending")).unwrap();
    let denied = tx.commit(&mut db).unwrap();
    assert_eq!(denied.checked_through, 0);
    assert_eq!(denied.status, TransactionStatus::Conflict);
    assert_eq!(db.pin(None).unwrap(), zero);
    let now = publish(&mut db, vec![put("a", "now exists")]);
    assert_eq!(tx.commit(&mut db).unwrap(), denied);
    let mut amended = tx.request().clone();
    amended.mutations[0].event_time = Some(99);
    assert!(matches!(
        db.transact(zero, &amended),
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        db.transact(now, tx.request()),
        Err(Error::RequestConflict)
    ));
    assert!(db.point(now, "b", Selector::Latest).unwrap().is_none());
    amended.request_id = "new-attempt".into();
    assert_eq!(
        db.transact(now, &amended).unwrap().status,
        TransactionStatus::Committed
    );
}

#[test]
fn a_tombstone_can_be_guarded_explicitly_for_restore() {
    let (_dir, mut db) = new_store();
    publish(&mut db, vec![put("a", "live")]);
    let tomb = publish(&mut db, vec![delete("a")]);
    let marker = db.point(tomb, "a", Selector::Latest).unwrap().unwrap();
    let mut tx = db.begin_transaction("restore").unwrap();
    tx.require(Condition::Version {
        entity: "a".into(),
        version: marker.id,
    })
    .unwrap();
    tx.write(Mutation {
        operation: Operation::Restore {
            payload: "renewed".into(),
        },
        ..put("a", "")
    })
    .unwrap();
    assert_eq!(tx.commit(&mut db).unwrap().sequence, Some(3));
    let cut = db.pin(None).unwrap();
    let restored = db.point(cut, "a", Selector::Latest).unwrap().unwrap();
    assert_eq!(restored.predecessor, Some(marker.id));
    assert_eq!(restored.operation.payload(), Some("renewed"));
}

#[test]
fn invalid_requests_do_not_claim_ids_and_unrelated_cuts_are_refused() {
    let (_dir, mut db) = new_store();
    let (_other, mut peer) = new_store();
    let mut tx = db.begin_transaction("try").unwrap();
    assert!(tx.commit(&mut db).is_err());
    assert!(tx.point(&peer, "a", Selector::Latest).is_err());
    assert!(tx.range(&db, "z", "a").is_err());
    assert!(
        tx.require(Condition::Version {
            entity: "a".into(),
            version: VersionId {
                transaction: 0,
                ordinal: 0
            }
        })
        .is_err()
    );
    tx.write(put("a", "one")).unwrap();
    assert!(tx.write(put("a", "two")).is_err());
    assert_eq!(tx.request().mutations.len(), 1);
    assert!(tx.commit(&mut peer).is_err());
    assert!(
        db.transact(
            Cut {
                sequence: 12,
                ..tx.base()
            },
            tx.request()
        )
        .is_err()
    );
    let mut input = tx.request().clone();
    input.mutations.push(Mutation {
        operation: Operation::Restore {
            payload: "no".into(),
        },
        ..put("b", "")
    });
    assert!(matches!(
        db.transact(tx.base(), &input),
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.outcome("try").unwrap(), None);
    assert_eq!(tx.commit(&mut db).unwrap().sequence, Some(1));
}

#[test]
fn bounded_range_never_returns_a_prefix_as_the_complete_predicate() {
    let (_dir, mut db) = new_store();
    for n in 0..5 {
        publish(
            &mut db,
            (0..256)
                .map(|i| put(&format!("row/{n}/{i}"), "payload"))
                .collect(),
        );
    }
    let mut tx = db.begin_transaction("large").unwrap();
    assert!(matches!(
        tx.range(&db, "row/", "row0"),
        Err(Error::Limit(_))
    ));
    assert!(tx.request().conditions.is_empty());
    tx.require(Condition::Range {
        start: "row/".into(),
        end: "row0".into(),
    })
    .unwrap();
    assert!(matches!(tx.commit(&mut db), Err(Error::Limit(_))));
    assert_eq!(db.outcome("large").unwrap(), None);
}
