use super::*;
use crate::{CommitRequest, Mutation, Operation, Selector, StoreOptions};
use std::sync::{Arc, mpsc};

#[test]
fn snapshot_can_read_while_the_writer_is_reserved() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "first".into(),
            mutations: vec![Mutation {
                entity: "k".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "old".into(),
                },
            }],
        })
        .unwrap();
    let cut = store.branch_pin("main", None).unwrap();
    let db = Arc::new(Database::new(store, false, 1, Default::default(), None, None).unwrap());
    let other = db.clone();
    let locked = db.writer().unwrap();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let bytes = Session::default()
            .dispatch(
                &other,
                Request::Point {
                    cut,
                    entity: "k".into(),
                    selector: Selector::Latest,
                },
                || false,
            )
            .unwrap();
        tx.send(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
            .unwrap();
    });
    let result = rx.recv_timeout(Duration::from_secs(5));
    drop(locked);
    worker.join().unwrap();
    assert_eq!(result.unwrap()["result"]["operation"]["payload"], "old");
}
