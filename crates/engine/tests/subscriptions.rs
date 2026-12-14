use qoredb::{
    CommitRequest, Condition, Error, Mutation, Operation, PageLimits, SearchOptions, Store,
    StoreOptions, TransactionStatus, backup,
};
use std::time::Duration;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    (dir, db)
}

fn write(id: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: ["order", "shipment"]
            .map(|k| Mutation {
                entity: k.into(),
                event_time: Some(22),
                operation: Operation::Put {
                    payload: format!("order {id}"),
                },
            })
            .into(),
    }
}

fn rows(n: usize) -> PageLimits {
    PageLimits {
        rows: n,
        ..Default::default()
    }
}

#[test]
fn immutable_outstanding_batch_and_duplicate_ack_across_growth() {
    let (_dir, mut db) = store();
    assert!(db.subscribe("", 0).is_err());
    assert!(db.subscribe("orders", 1).is_err());
    db.subscribe("orders", 0).unwrap();
    db.index_text(None).unwrap();
    let stream = db.subscriber("orders").unwrap();
    let empty = stream.poll(rows(1)).unwrap();
    assert_eq!(empty.through, 0);
    assert!(empty.token.is_none());
    db.commit(&write("a")).unwrap();
    db.commit(&write("b")).unwrap();
    let tiny = PageLimits {
        bytes: 1,
        ..rows(1)
    };
    assert!(matches!(stream.poll(tiny), Err(Error::Limit(_))));
    assert!(stream.status().unwrap().pending_through.is_none());
    let first = stream.poll(rows(10)).unwrap();
    assert_eq!((first.after, first.through, first.cut.sequence), (0, 2, 2));
    assert_eq!(first.items, db.feed(first.cut, 0, rows(10)).unwrap().items);
    db.commit(&write("c")).unwrap();
    db.commit(&write("d")).unwrap();
    assert_eq!(first, stream.poll(rows(4)).unwrap());
    for limits in [
        rows(1),
        PageLimits {
            examined: 1,
            ..rows(20)
        },
        PageLimits {
            bytes: first.decoded_bytes - 1,
            ..rows(2)
        },
    ] {
        assert!(matches!(stream.poll(limits), Err(Error::Limit(_))));
    }
    let status = stream.status().unwrap();
    assert_eq!(
        (status.pending_through, status.acknowledged, status.lag),
        (Some(2), 0, 4)
    );
    let first_id = first.token.unwrap();
    stream.ack(&first_id).unwrap();
    let second = stream.poll(rows(1)).unwrap();
    assert_eq!(second.through, 3);
    assert_eq!(second.items[0].events.len(), 2);
    let repeated = stream.ack(&first_id).unwrap();
    assert_eq!(
        (repeated.acknowledged, repeated.pending_through),
        (2, Some(3))
    );
    assert_eq!(db.subscribe("orders", 0).unwrap(), repeated);
    assert!(db.subscribe("orders", 3).is_err());
    stream.ack(&second.token.unwrap()).unwrap();
    assert!(stream.ack(&first_id).is_err());
    let end = stream.poll(rows(256)).unwrap();
    assert_eq!((end.after, end.through), (3, 4));
    let final_state = stream.ack(&end.token.unwrap()).unwrap();
    assert_eq!(final_state.lag, 0);
    assert_eq!(db.text_progress().unwrap().unwrap().through, 4);
    assert_eq!(
        db.search(db.pin(None).unwrap(), "order", &SearchOptions::default())
            .unwrap()
            .total_hits,
        2
    );
}

#[test]
fn live_consumers_do_not_pin_the_writer_and_only_see_committed_positions() {
    let (_dir, mut db) = store();
    db.subscribe("fast", 0).unwrap();
    db.subscribe("slow", 0).unwrap();
    let fast = db.subscriber("fast").unwrap();
    let slow = db.subscriber("slow").unwrap();
    let (events, received) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        for seq in 1..=3 {
            let batch = fast.wait(rows(1), Duration::from_secs(10)).unwrap();
            assert_eq!(batch.items.len(), 1);
            assert_eq!(batch.items[0].sequence, seq);
            assert_eq!(batch.items[0].events.len(), 2);
            let token = batch.token.unwrap();
            fast.ack(&token).unwrap();
            events.send(token).unwrap();
        }
    });
    let next = || received.recv_timeout(Duration::from_secs(5)).unwrap();
    db.commit(&write("first")).unwrap();
    let foreign = next();
    let stalled = slow.poll(rows(1)).unwrap();
    assert!(slow.ack(&foreign).is_err());
    let mut read = db.begin_transaction("check").unwrap();
    read.require(Condition::Head {}).unwrap();
    assert_eq!(
        read.commit(&mut db).unwrap().status,
        TransactionStatus::ReadOnly
    );
    let mut tx = db.begin_transaction("second").unwrap();
    for m in write("second").mutations {
        tx.write(m).unwrap();
    }
    tx.commit(&mut db).unwrap();
    next();
    tx.commit(&mut db).unwrap();
    let mut stale = read.request().clone();
    stale.request_id = "stale".into();
    assert_eq!(
        db.transact(read.base(), &stale).unwrap().status,
        TransactionStatus::Conflict
    );
    db.commit(&write("third")).unwrap();
    next();
    thread.join().unwrap();
    assert_eq!(db.subscriber("fast").unwrap().status().unwrap().lag, 0);
    assert_eq!(slow.status().unwrap().lag, 3);
    assert_eq!(slow.poll(rows(3)).unwrap(), stalled);
    slow.ack(&stalled.token.unwrap()).unwrap();
    let catchup = slow.poll(rows(2)).unwrap();
    assert_eq!(
        catchup.items.iter().map(|t| t.sequence).collect::<Vec<_>>(),
        [2, 3]
    );
    slow.ack(&catchup.token.unwrap()).unwrap();
    assert!(
        slow.wait(rows(2), Duration::from_millis(1))
            .unwrap()
            .token
            .is_none()
    );
    assert_eq!(db.info().unwrap().head, 3);
}

#[test]
fn closing_the_source_releases_idle_waiters_and_an_old_handle_cannot_follow_a_reopen() {
    let (dir, mut db) = store();
    db.subscribe("live", 0).unwrap();
    let sub = db.subscriber("live").unwrap();
    let (sender, received) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        sender
            .send(sub.wait(rows(1), Duration::from_secs(30)))
            .unwrap();
    });
    drop(db);
    assert!(matches!(
        received.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err(Error::Invalid(_))
    ));
    thread.join().unwrap();
    let db = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(db.subscriber("live").unwrap().status().unwrap().lag, 0);
}

#[test]
fn backup_restores_exact_pending_offer_and_older_backups_cannot_accept_later_tokens() {
    let (dir, mut db) = store();
    let root = dir.path().join("db");
    let before = dir.path().join("before");
    let pending = dir.path().join("pending");
    let options = backup::BackupOptions::default();
    db.subscribe("orders", 0).unwrap();
    db.commit(&write("a")).unwrap();
    drop(db);
    backup::backup(&root, &before, options).unwrap();
    let db = Store::open(&root, StoreOptions::default()).unwrap();
    let original = db.subscriber("orders").unwrap().poll(rows(2)).unwrap();
    let token = original.token.as_ref().unwrap();
    drop(db);
    backup::backup(&root, &pending, options).unwrap();
    for (name, package) in [("older", before), ("current", pending)] {
        let copy = dir.path().join(name);
        backup::restore(&package, &copy, options).unwrap();
        let db = Store::open(&copy, StoreOptions::default()).unwrap();
        let consumer = db.subscriber("orders").unwrap();
        let page = consumer.poll(rows(2)).unwrap();
        if name == "older" {
            assert_eq!(page.items, original.items);
            assert_ne!(page.token, original.token);
            assert!(consumer.ack(token).is_err());
            assert_eq!(consumer.status().unwrap().acknowledged, 0);
        } else {
            assert_eq!(page, original);
            assert_eq!(consumer.ack(token).unwrap().lag, 0);
        }
    }
}
