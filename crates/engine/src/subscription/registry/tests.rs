use super::*;
use crate::{CommitRequest, Mutation, Operation, PageLimits, Store, StoreOptions, schema};
use redb::ReadableDatabase;

fn fixture() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "request".into(),
            mutations: vec![Mutation {
                entity: "order".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "first".into(),
                },
            }],
        })
        .unwrap();
    store.subscribe("reader", 0).unwrap();
    (tmp, store)
}

fn load(db: &Store) -> State {
    let read = db.db.begin_read().unwrap();
    find(&read, &db.info().unwrap(), "reader").unwrap().unwrap()
}

#[test]
fn wrong_consumer_or_missing_row_never_resets_the_checkpoint() {
    for swapped in [true, false] {
        let (_dir, mut db) = fixture();
        db.subscribe("another", 1).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut rows = tx.open_table(CONSUMERS).unwrap();
            if swapped {
                let bytes = rows.get("another").unwrap().unwrap().value().to_vec();
                rows.insert("reader", bytes.as_slice()).unwrap();
            } else {
                rows.remove("reader").unwrap();
            }
        }
        tx.commit().unwrap();
        assert!(matches!(db.subscribe("reader", 0), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn changed_and_resealed_payload_cannot_be_redelivered_or_acknowledged() {
    for ack in [true, false] {
        let (_dir, db) = fixture();
        let reader = db.subscriber("reader").unwrap();
        let mut delivery = reader.poll(PageLimits::default()).unwrap();
        let token = delivery.token.unwrap();
        let before = load(&db);
        let group = &mut delivery.items[0];
        group.events[0].operation = Operation::Put {
            payload: "changed".into(),
        };
        let bytes = frame::encode(group, &RuleCompression).unwrap();
        let tx = db.begin_write().unwrap();
        tx.open_table(schema::FRAMES)
            .unwrap()
            .insert(1, bytes.as_slice())
            .unwrap();
        tx.commit().unwrap();
        let result = if ack {
            reader.ack(&token).map(|_| ())
        } else {
            reader.poll(PageLimits::default()).map(|_| ())
        };
        assert!(matches!(result, Err(Error::Corrupt(_))));
        let read = db.db.begin_read().unwrap();
        let info = schema::read_info(&read).unwrap();
        assert_eq!(find(&read, &info, "reader").unwrap(), Some(before));
    }
}

#[test]
fn a_stale_worker_cannot_overwrite_a_newer_checkpoint() {
    let (_dir, db) = fixture();
    let worker = db.subscriber("reader").unwrap();
    let stale = load(&db);
    let delivery = worker.poll(PageLimits::default()).unwrap();
    let proposed = load(&db);
    worker.ack(&delivery.token.unwrap()).unwrap();
    assert!(matches!(
        persist(&db.db, db.mode, &db.poisoned, Some(&stale), &proposed),
        Err(Error::Invalid(_))
    ));
    assert_eq!(worker.status().unwrap().acknowledged, 1);
    assert!(worker.poll(PageLimits::default()).unwrap().items.is_empty());
}
