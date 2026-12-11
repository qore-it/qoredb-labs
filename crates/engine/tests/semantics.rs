use qoredb::{
    CommitRequest, Error, Mutation, Operation, PageLimits, Selector, Store, StoreOptions, VersionId,
};

fn request(id: &str, entity: &str, at: i64, operation: Operation) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: Some(at),
            operation,
        }],
    }
}

fn put(payload: &str) -> Operation {
    Operation::Put {
        payload: payload.into(),
    }
}

fn delete() -> Operation {
    Operation::Delete {
        reason: "fixture".into(),
    }
}

#[test]
fn pinned_recorded_and_effective_views_survive_deletion_and_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("db");
    let options = StoreOptions::default();
    let mut db = Store::create(&root, options).unwrap();
    let blue = request("blue", "é", 20, put("blue"));
    let red = request("red", "é", 10, put("red"));
    let blue_receipt = db.commit(&blue).unwrap();
    let early = db.pin(None).unwrap();
    let red_receipt = db.commit(&red).unwrap();
    let mixed = db.pin(None).unwrap();
    let deleted = db.commit(&request("delete", "é", 30, delete())).unwrap();
    db.commit(&request("del-again", "é", 30, delete())).unwrap();
    let tomb = db.pin(None).unwrap();
    db.commit(&request(
        "restored",
        "é",
        40,
        Operation::Restore {
            payload: String::new(),
        },
    ))
    .unwrap();
    let final_cut = db.pin(None).unwrap();
    drop(db);

    let mut db = Store::open(&root, options).unwrap();
    assert_eq!(db.commit(&red).unwrap(), red_receipt);
    assert_eq!(db.commit(&blue).unwrap(), blue_receipt);
    assert!(matches!(
        db.commit(&request("red", "é", 10, put("different"))),
        Err(Error::RequestConflict)
    ));
    let at = |cut, selector| db.point(cut, "é", selector).unwrap().unwrap();
    assert_eq!(
        at(early, Selector::Latest).operation.payload(),
        Some("blue")
    );
    assert_eq!(at(mixed, Selector::Latest).operation.payload(), Some("red"));
    assert_eq!(
        at(mixed, Selector::EventTime(100)).operation.payload(),
        Some("blue")
    );
    assert_eq!(
        at(tomb, Selector::EventTime(30)).id.transaction,
        tomb.sequence
    );
    assert_eq!(
        at(final_cut, Selector::Oldest).operation.payload(),
        Some("blue")
    );
    let last = at(final_cut, Selector::Latest);
    assert_eq!(last.operation.payload(), Some(""));
    let (marker, content) = db.deleted_content(tomb, "é").unwrap().unwrap();
    assert_eq!(marker.predecessor.unwrap().transaction, deleted.sequence);
    assert_eq!(content.unwrap().operation.payload(), Some("red"));
    assert!(
        db.point(tomb, "é", Selector::Exact(last.id))
            .unwrap()
            .is_none()
    );
    assert!(
        db.point(
            final_cut,
            "é",
            Selector::Exact(VersionId {
                transaction: 1,
                ordinal: 1
            })
        )
        .unwrap()
        .is_none()
    );
    assert!(
        db.point(final_cut, "missing", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert_eq!(db.info().unwrap().logical_payload_bytes, 7);
}

#[test]
fn invalid_second_operation_rolls_back_indexes_and_never_claims_its_request() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
    let mut batch = request("batch", "written-first", 0, put("value"));
    batch.mutations.push(Mutation {
        entity: "not-deleted".into(),
        event_time: Some(7),
        operation: Operation::Restore {
            payload: "invalid".into(),
        },
    });
    assert!(matches!(db.commit(&batch), Err(Error::Invalid(_))));
    let cut = db.pin(None).unwrap();
    assert_eq!(cut.sequence, 0);
    assert!(
        db.point(cut, "written-first", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert!(
        db.feed(cut, 0, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );
    batch.mutations[1].operation = put("now-valid");
    assert_eq!(db.commit(&batch).unwrap().sequence, 1);
    let page = db
        .feed(
            db.pin(None).unwrap(),
            0,
            PageLimits {
                rows: 1,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert_eq!(page.items.len(), 1);
    let tx = &page.items[0];
    assert_eq!(tx.events.len(), 2);
    assert_eq!(tx.events[1].id.ordinal, 1);
    assert!(page.next.is_none());
    let tiny = PageLimits {
        bytes: 1,
        ..PageLimits::default()
    };
    assert!(matches!(
        db.feed(db.pin(None).unwrap(), 0, tiny),
        Err(Error::Limit(_))
    ));
    assert_eq!(db.info().unwrap().events, 2);
}

#[test]
fn pagination_respects_examination_budgets_and_never_resurrects() {
    let tmp = tempfile::tempdir().unwrap();
    let options = StoreOptions::default();
    let mut db = Store::create(tmp.path().join("db"), options).unwrap();
    db.commit(&request("a1", "a", 10, put("inherited")))
        .unwrap();
    let before = db.pin(None).unwrap();
    db.commit(&request("a2", "a", 11, delete())).unwrap();
    db.commit(&request("b1", "b", 9, put("visible"))).unwrap();
    let cut = db.pin(None).unwrap();
    let budget = PageLimits {
        rows: 1,
        examined: 1,
        ..PageLimits::default()
    };
    let page = db.range(cut, None, budget).unwrap();
    assert_eq!(page.examined, 1);
    assert!(page.items.is_empty());
    assert_eq!(page.next.as_deref(), Some("a"));
    let next = db.range(cut, page.next.as_deref(), budget).unwrap();
    assert_eq!(
        next.items
            .iter()
            .map(|v| v.entity.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
    assert!(next.next.is_none());
    let pinned = db.range(before, None, PageLimits::default()).unwrap();
    assert_eq!(
        pinned
            .items
            .iter()
            .map(|v| v.entity.as_str())
            .collect::<Vec<_>>(),
        ["a"]
    );
    let h1 = db.history(cut, "a", 0, budget).unwrap();
    let h2 = db.history(cut, "a", h1.next.unwrap(), budget).unwrap();
    assert_eq!(h1.items[0].operation.payload(), Some("inherited"));
    assert!(h2.items[0].operation.is_deleted());
    assert!(h2.next.is_none());
    assert!(
        db.history(cut, "a", cut.sequence, budget)
            .unwrap()
            .items
            .is_empty()
    );
    let f1 = db.feed(cut, 0, budget).unwrap();
    db.commit(&request("c1", "c", 100, put("beyond cut")))
        .unwrap();
    let f2 = db
        .feed(cut, f1.next.unwrap(), PageLimits::default())
        .unwrap();
    assert_eq!(
        f2.items.iter().map(|tx| tx.sequence).collect::<Vec<_>>(),
        [2, 3]
    );
    let audit1 = db.audit_page(cut, 0, budget).unwrap();
    let audit2 = db
        .audit_page(cut, audit1.next.unwrap(), PageLimits::default())
        .unwrap();
    assert_eq!(audit1.transactions + audit2.transactions, 3);
    assert_eq!(audit1.events + audit2.events, 3);
    assert_eq!(
        audit1.logical_payload_bytes + audit2.logical_payload_bytes,
        16
    );
    assert!(audit2.next.is_none());
    let foreign = Store::create(tmp.path().join("other"), options)
        .unwrap()
        .pin(None)
        .unwrap();
    assert!(matches!(
        db.point(foreign, "a", Selector::Latest),
        Err(Error::Invalid(_))
    ));
}
