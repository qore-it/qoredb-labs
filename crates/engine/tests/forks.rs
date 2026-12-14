use qoredb::{
    BranchCut, BranchVersion, CommitRequest, Condition, Conflict, Error, Mutation, Operation,
    PageLimits, SearchOptions, SearchPath, SearchSelector, Selector, Store, StoreOptions,
    TransactionRequest, TransactionStatus, VersionId, backup,
};

fn new_store() -> (tempfile::TempDir, Store) {
    let parent = tempfile::tempdir().unwrap();
    let store = Store::create(parent.path().join("db"), StoreOptions::default()).unwrap();
    (parent, store)
}

fn put(key: &str, time: i64, text: &str) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: text.into(),
        },
    }
}

fn delete(key: &str, time: i64) -> Mutation {
    Mutation {
        operation: Operation::Delete {
            reason: "private removal".into(),
        },
        ..put(key, time, "")
    }
}

fn write(db: &mut Store, name: &str, id: &str, mutations: Vec<Mutation>) -> BranchCut {
    let request = TransactionRequest {
        request_id: id.into(),
        conditions: vec![],
        mutations,
    };
    let base = db.branch_pin(name, None).unwrap();
    let result = db.branch_transact(&base, &request).unwrap();
    assert_eq!(result.outcome.status, TransactionStatus::Committed);
    assert_eq!(db.branch_outcome(name, id).unwrap(), Some(result.clone()));
    assert_eq!(db.branch_transact(&base, &request).unwrap(), result);
    db.branch_pin(name, None).unwrap()
}

fn main_commit(db: &mut Store, id: &str, mutations: Vec<Mutation>) -> BranchCut {
    db.commit(&CommitRequest {
        request_id: id.into(),
        mutations,
    })
    .unwrap();
    db.branch_pin("main", None).unwrap()
}

fn point(db: &Store, cut: &BranchCut, key: &str, selector: Selector) -> BranchVersion {
    db.branch_point(cut, key, selector).unwrap().unwrap()
}

fn page() -> PageLimits {
    PageLimits {
        rows: 1,
        examined: 1,
        ..Default::default()
    }
}

#[test]
fn bounded_ancestry_rejects_too_deep_a_fork_without_a_partial_registration() {
    let (_dir, mut db) = new_store();
    let mut base = main_commit(&mut db, "initial", vec![put("root", 0, "origin")]);
    for depth in 1..=16 {
        let name = format!("level-{depth}");
        let info = db.fork(&name, &base).unwrap();
        assert_eq!(info.depth, depth);
        base = db.branch_pin(&name, None).unwrap();
    }
    assert!(matches!(db.fork("too-far", &base), Err(Error::Limit(_))));
    assert_eq!(db.branches(None, 1).unwrap().inventory.named_branches, 16);
    assert_eq!(point(&db, &base, "root", Selector::Latest).origin, "main");
}

#[test]
fn forking_a_large_history_installs_only_a_reference() {
    let (_parent, mut db) = new_store();
    let source = main_commit(
        &mut db,
        "first",
        vec![put("blob", 0, &"x".repeat(1_000_000))],
    );
    let before = db.info().unwrap();
    for name in ["x", "a", "b"] {
        let branch = db.fork(name, &source).unwrap();
        assert_eq!(branch.own_frame_bytes, 0);
        assert_eq!(branch.own_payload_bytes, 0);
        assert_eq!(branch.head, 1);
        assert_eq!(branch, db.fork(name, &source).unwrap());
    }
    let first = db.branches(None, 2).unwrap();
    assert_eq!(first.next.as_deref(), Some("b"));
    let second = db.branches(first.next.as_deref(), 2).unwrap();
    assert_eq!(second.items[0].name, "x");
    assert!(second.next.is_none());
    assert_eq!(second.inventory, first.inventory);
    assert_eq!(
        first.inventory.logical_payload_bytes,
        before.logical_payload_bytes
    );
    assert_eq!(
        first.inventory.stored_frame_bytes,
        before.stored_frame_bytes
    );
    write(&mut db, "a", "edit", vec![put("blob", 1, "small")]);
    let summary = db.branches(None, 1).unwrap();
    assert_eq!(summary.inventory.logical_payload_bytes, 1_000_005);
    assert_eq!(summary.inventory.events, 2);
    assert_eq!(summary.inventory.branch_transactions, 1);
    assert_eq!(
        summary.inventory.stored_frame_bytes,
        before.stored_frame_bytes + summary.items[0].own_frame_bytes
    );
    assert_eq!(db.info().unwrap(), before);
}

#[test]
fn sibling_positions_keep_distinct_origins_and_main_subscriptions_stay_on_main() {
    let (_dir, mut db) = new_store();
    db.index_text(None).unwrap();
    let base = main_commit(
        &mut db,
        "base",
        vec![put("key", 10, "red apple"), put("old", 0, "one")],
    );
    db.subscribe("main-events", 1).unwrap();
    let subscriber = db.subscriber("main-events").unwrap();
    let a = db.fork("a", &base).unwrap();
    let b = db.fork("b", &base).unwrap();
    let left = write(
        &mut db,
        "a",
        "change",
        vec![put("key", 20, "left"), delete("old", 20)],
    );
    let right = write(&mut db, "b", "change", vec![put("key", 30, "right")]);
    assert_eq!(subscriber.status().unwrap().lag, 0);
    assert!(db.outcome("change").unwrap().is_none());
    main_commit(&mut db, "change", vec![put("key", 40, "main")]);
    let stream = subscriber.poll(page()).unwrap();
    assert_eq!(stream.items[0].events[0].operation.payload(), Some("main"));
    assert_eq!(stream.items.len(), 1);
    let id = Selector::Exact(VersionId {
        transaction: 2,
        ordinal: 0,
    });
    let first = point(&db, &left, "key", id);
    let second = point(&db, &right, "key", id);
    assert_eq!(first.version.id, second.version.id);
    assert_eq!(first.origin_id, a.branch_id);
    assert_eq!(second.origin_id, b.branch_id);
    assert_ne!(first.origin_id, second.origin_id);
    assert_eq!(first.version.operation.payload(), Some("left"));
    assert_eq!(second.version.operation.payload(), Some("right"));
    assert_eq!(first.predecessor_origin.as_deref(), Some("main"));
    assert!(
        point(&db, &left, "old", Selector::Latest)
            .version
            .operation
            .is_deleted()
    );
    assert!(
        !point(&db, &right, "old", Selector::Latest)
            .version
            .operation
            .is_deleted()
    );
    let a_group = db.branch_feed(&left, 1, page()).unwrap().items.remove(0);
    let b_group = db.branch_feed(&right, 1, page()).unwrap().items.remove(0);
    assert!(a.created < b.created && b.created < a_group.order && a_group.order < b_group.order);
    assert_eq!(a_group.events.len(), 2);
    assert_eq!(a_group.events[1].prior_live_origin.as_deref(), Some("main"));
    assert!(matches!(
        db.branch_feed(&left, 1, PageLimits { bytes: 1, ..page() }),
        Err(Error::Limit(_))
    ));
    let main = db.pin(None).unwrap();
    assert_eq!(
        db.search(main, "left", &SearchOptions::default())
            .unwrap()
            .total_hits,
        0
    );
    assert_eq!(db.text_progress().unwrap().unwrap().through, 2);
    assert_eq!(
        db.audit_page(main, 0, PageLimits::default())
            .unwrap()
            .events,
        3
    );
}

#[test]
fn nested_forks_keep_exact_frozen_cuts_late_ties_and_tombstones() {
    let (parent, mut db) = new_store();
    let old = main_commit(
        &mut db,
        "root",
        vec![put("k", 40, "initial"), put("z", 1, "present")],
    );
    main_commit(
        &mut db,
        "future",
        vec![put("k", 99, "not inherited"), put("a", 1, "hidden")],
    );
    db.fork("trial", &old).unwrap();
    let late = write(&mut db, "trial", "late", vec![put("k", 20, "correction")]);
    write(
        &mut db,
        "trial",
        "parent-only",
        vec![put("k", 40, "hidden"), put("b", 1, "later")],
    );
    db.fork("deep", &late).unwrap();
    let inherited = db.branch_pin("deep", None).unwrap();
    assert_eq!(
        point(&db, &inherited, "k", Selector::Latest).origin,
        "trial"
    );
    assert_eq!(
        point(&db, &inherited, "k", Selector::EventTime(99)).origin,
        "main"
    );
    let tomb = write(&mut db, "deep", "delete", vec![delete("k", 40)]);
    let marker = point(&db, &tomb, "k", Selector::EventTime(40));
    assert!(marker.version.operation.is_deleted());
    assert_eq!(marker.prior_live_origin.as_deref(), Some("trial"));
    let restored = write(
        &mut db,
        "deep",
        "restore",
        vec![Mutation {
            operation: Operation::Restore {
                payload: "recovered".into(),
            },
            ..put("k", 41, "")
        }],
    );
    let earliest = db.branch_pin("deep", Some(1)).unwrap();
    db.fork("back", &earliest).unwrap();
    let short = write(&mut db, "back", "early", vec![put("k", 12, "short")]);
    drop(db);
    let db = Store::open(parent.path().join("db"), StoreOptions::default()).unwrap();
    let mut after = 0;
    let mut history = Vec::new();
    loop {
        let chunk = db.branch_history(&restored, "k", after, page()).unwrap();
        history.extend(chunk.items);
        let Some(next) = chunk.next else { break };
        after = next;
    }
    assert_eq!(
        history
            .iter()
            .map(|v| v.origin.as_str())
            .collect::<Vec<_>>(),
        ["main", "trial", "deep", "deep"]
    );
    assert_eq!(history[3].predecessor_origin.as_deref(), Some("deep"));
    assert_eq!(history[0], point(&db, &restored, "k", Selector::Oldest));
    assert_eq!(
        history[1],
        point(&db, &restored, "k", Selector::EventTime(35))
    );
    assert_eq!(
        history[2],
        point(&db, &restored, "k", Selector::EventTime(40))
    );
    assert!(
        db.branch_point(&restored, "a", Selector::Latest)
            .unwrap()
            .is_none()
    );
    let tomb_range = db.branch_range(&tomb, None, page()).unwrap();
    assert!(tomb_range.items.is_empty());
    assert_eq!(tomb_range.next.as_deref(), Some("k"));
    let tail = db
        .branch_range(&tomb, tomb_range.next.as_deref(), page())
        .unwrap();
    assert_eq!(tail.items[0].version.entity, "z");
    assert_eq!(
        point(&db, &short, "k", Selector::Latest)
            .predecessor_origin
            .as_deref(),
        Some("main")
    );
    let audit = db
        .branch_audit(&restored, 0, PageLimits::default())
        .unwrap();
    assert_eq!((audit.transactions, audit.events), (4, 5));
}

#[test]
fn search_pages_and_pins_cannot_move_between_siblings_or_stores() {
    let (_dir, mut db) = new_store();
    let (_other, mut foreign) = new_store();
    let base = main_commit(
        &mut db,
        "both",
        vec![put("one", 1, "red"), put("two", 1, "red")],
    );
    for name in ["left", "right"] {
        db.fork(name, &base).unwrap();
    }
    let left = db.branch_pin("left", None).unwrap();
    let right = db.branch_pin("right", None).unwrap();
    let mut options = SearchOptions {
        rows: 1,
        ..Default::default()
    };
    let first = db.branch_search(&left, "red", &options).unwrap();
    assert_eq!(first.path, SearchPath::Scan);
    options.after = first.next;
    assert!(options.after.is_some());
    assert!(db.branch_search(&right, "red", &options).is_err());
    assert!(db.search(db.pin(None).unwrap(), "red", &options).is_err());
    let newer = write(&mut db, "left", "replace", vec![put("two", 2, "blue")]);
    assert_eq!(
        db.branch_search(&left, "red", &options).unwrap().items[0]
            .version
            .version
            .entity,
        "two"
    );
    options.after = None;
    assert_eq!(
        db.branch_search(&newer, "red", &options)
            .unwrap()
            .total_hits,
        1
    );
    options.selector = SearchSelector::All;
    assert_eq!(
        db.branch_search(&newer, "red", &options)
            .unwrap()
            .total_hits,
        2
    );
    let mut mixed = left.clone();
    mixed.branch_id = right.branch_id;
    assert!(db.branch_point(&mixed, "one", Selector::Latest).is_err());
    assert!(db.fork("bad", &mixed).is_err());
    assert!(foreign.fork("bad", &base).is_err());
    assert!(db.fork("left", &right).is_err());
    assert!(db.fork("main", &base).is_err());
    assert!(db.branch_pin("right", Some(2)).is_err());
}

#[test]
fn guards_compare_only_the_visible_lineage_and_bind_retries_after_restore() {
    let (dir, mut db) = new_store();
    let base = db.branch_pin("main", None).unwrap();
    db.fork("scratch", &base).unwrap();
    let empty = db.branch_pin("scratch", None).unwrap();
    main_commit(&mut db, "claim", vec![put("slot/1", 1, "parent")]);
    let check = Condition::Empty {
        start: "slot/".into(),
        end: "slot0".into(),
    };
    let claim = TransactionRequest {
        request_id: "claim".into(),
        conditions: vec![check.clone()],
        mutations: vec![put("slot/2", 1, "child")],
    };
    let first = db.branch_transact(&empty, &claim).unwrap();
    assert_eq!(first.outcome.status, TransactionStatus::Committed);
    let stale = TransactionRequest {
        request_id: "stale".into(),
        conditions: vec![check],
        mutations: vec![put("other", 1, "wrong")],
    };
    let conflict = db.branch_transact(&empty, &stale).unwrap();
    assert_eq!(
        conflict.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    let next = db.branch_pin("scratch", None).unwrap();
    assert!(matches!(
        db.branch_transact(&next, &claim),
        Err(Error::RequestConflict)
    ));
    let read = TransactionRequest {
        request_id: "read".into(),
        conditions: vec![Condition::Head {}],
        mutations: vec![],
    };
    let readonly = db.branch_transact(&next, &read).unwrap();
    assert_eq!(readonly.outcome.status, TransactionStatus::ReadOnly);
    let before = db.branches(None, 1).unwrap().inventory;
    assert_eq!(before.branch_decisions, 3);
    assert_eq!(before.branch_transactions, 1);
    let bad = TransactionRequest {
        request_id: "bad".into(),
        conditions: vec![],
        mutations: vec![
            put("first", 1, "no"),
            Mutation {
                operation: Operation::Restore {
                    payload: "no".into(),
                },
                ..put("missing", 1, "")
            },
        ],
    };
    assert!(db.branch_transact(&next, &bad).is_err());
    assert_eq!(db.branches(None, 1).unwrap().inventory, before);
    drop(db);
    let package = dir.path().join("backup");
    let copy = dir.path().join("restored");
    backup::backup(&dir.path().join("db"), &package, Default::default()).unwrap();
    backup::restore(&package, &copy, Default::default()).unwrap();
    let mut db = Store::open(copy, StoreOptions::default()).unwrap();
    assert_eq!(db.branch_transact(&empty, &claim).unwrap(), first);
    assert_eq!(db.branch_transact(&empty, &stale).unwrap(), conflict);
    assert_eq!(db.branch_transact(&next, &read).unwrap(), readonly);
    assert_eq!(db.branches(None, 1).unwrap().inventory, before);
}
