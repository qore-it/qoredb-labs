use super::*;
mod arrivals;
use crate::{
    Condition, Mutation, Operation, PageLimits, SearchOptions, Selector, StoreOptions,
    TransactionRequest,
};

pub(super) fn put(id: &str, text: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: "shared".into(),
            event_time: Some(1),
            operation: Operation::Put {
                payload: text.into(),
            },
        }],
    }
}

fn queued(
    db: &Writer,
    rows: Vec<CommitRequest>,
    width: usize,
) -> (CommitStats, Vec<Result<Receipt>>) {
    let (tx, rx) = mpsc::sync_channel(rows.len());
    let mut clients = Vec::new();
    for row in rows {
        let (reply, client) = mpsc::sync_channel(1);
        tx.send((row, reply)).unwrap();
        clients.push(client);
    }
    drop(tx);
    let counters = Arc::new(Mutex::new(CommitStats {
        group_size: width,
        ..Default::default()
    }));
    drain(rx, db, &counters, width, None);
    let stats = *counters.lock().unwrap();
    (
        stats,
        clients
            .into_iter()
            .map(|client| client.try_recv().unwrap())
            .collect(),
    )
}

#[test]
fn saturated_queue_keeps_one_feed_position_per_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    store.index_text(None).unwrap();
    store.subscribe("live", 0).unwrap();
    let consumer = store.subscriber("live").unwrap();
    let db = Arc::new(Mutex::new(store));
    let requests: Vec<_> = (1..=17)
        .map(|n| put(&format!("row-{n}"), &format!("token{n}")))
        .collect();
    let (counters, results) = queued(&db, requests.clone(), 8);
    assert_eq!(
        counters,
        CommitStats {
            requests: 17,
            positions: 17,
            durable_commits: 3,
            shared_commits: 2,
            shared_positions: 16,
            group_size: 8,
            largest_group: 8,
            ..Default::default()
        }
    );
    let mut store = db.lock().unwrap();
    let delivery = consumer.poll(PageLimits::default()).unwrap();
    for (i, (request, result)) in requests.iter().zip(results).enumerate() {
        let receipt = result.unwrap();
        assert_eq!(receipt.sequence, i as u64 + 1);
        assert_eq!(store.commit(request).unwrap(), receipt);
        assert_eq!(delivery.items[i].request_id, request.request_id);
        let cut = store.pin(Some(receipt.sequence)).unwrap();
        let point = store
            .point(cut, "shared", Selector::EventTime(1))
            .unwrap()
            .unwrap();
        assert_eq!(point.id.transaction, receipt.sequence);
        let text = request.mutations[0].operation.payload().unwrap();
        assert_eq!(
            store
                .search(cut, text, &SearchOptions::default())
                .unwrap()
                .items[0]
                .version,
            point
        );
    }
    assert_eq!(store.info().unwrap().head, 17);
    assert_eq!(
        consumer
            .ack(delivery.token.as_ref().unwrap())
            .unwrap()
            .acknowledged,
        17
    );
}

#[test]
fn grouped_tail_keeps_exact_positions_and_counters_above_a_pool_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let pool = dir.path().join("pool");
    for i in 0..8 {
        std::fs::create_dir_all(pool.join(format!("slot-{i}"))).unwrap();
    }
    let mut store = Store::create(&root, Default::default()).unwrap();
    for i in 1..=4 {
        store.commit(&put(&format!("seed-{i}"), "before")).unwrap();
    }
    store.index_text(None).unwrap();
    crate::partition::Batch::prepare(&store, 4, 0)
        .unwrap()
        .unwrap()
        .install(&mut store)
        .unwrap();
    drop(store);
    let mut store = Store::open_pool(&root, Default::default(), &pool).unwrap();
    crate::partition::Transfer::prepare(&store)
        .unwrap()
        .unwrap()
        .install(&mut store)
        .unwrap();
    let cut = store.pin(None).unwrap();
    let before = store.info().unwrap();
    let db = Arc::new(Mutex::new(store));
    let rows: Vec<_> = (0..8)
        .map(|i| put(&format!("tail-{i}"), &format!("after{i}")))
        .collect();
    let (stats, results) = queued(&db, rows.clone(), 8);
    assert_eq!((stats.positions, stats.durable_commits), (8, 1));
    drop(db);
    let mut db = Store::open_pool(&root, Default::default(), &pool).unwrap();
    let info = db.info().unwrap();
    assert_eq!(
        (info.head, info.events, info.logical_payload_bytes),
        (12, 12, before.logical_payload_bytes + 48)
    );
    assert!(info.stored_frame_bytes > before.stored_frame_bytes);
    assert_eq!(db.tier().unwrap().through, 4);
    assert_eq!(
        db.point(cut, "shared", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("before")
    );
    for (i, (row, receipt)) in rows.iter().zip(results).enumerate() {
        let receipt = receipt.unwrap();
        assert_eq!(receipt.sequence, 5 + i as u64);
        assert_eq!(db.commit(row).unwrap(), receipt);
        let cut = db.pin(Some(receipt.sequence)).unwrap();
        let event = db
            .point(cut, "shared", Selector::EventTime(1))
            .unwrap()
            .unwrap();
        assert_eq!(event.id.transaction, receipt.sequence);
        let text = row.mutations[0].operation.payload().unwrap();
        assert_eq!(
            db.search(cut, text, &SearchOptions::default())
                .unwrap()
                .items[0]
                .version,
            event
        );
    }
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .transactions,
        12
    );
}

#[test]
fn replay_duplicate_guarded_id_and_invalid_restore_are_isolated_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    store.index_text(None).unwrap();
    let base = store.pin(None).unwrap();
    store
        .transact(
            base,
            &TransactionRequest {
                request_id: "read".into(),
                conditions: vec![Condition::Head {}],
                mutations: vec![],
            },
        )
        .unwrap();
    let db = Arc::new(Mutex::new(store));
    let mut bad = put("bad", "never");
    bad.mutations[0].operation = Operation::Restore {
        payload: "never".into(),
    };
    let (stats, mut responses) = queued(&db, vec![put("a", "one"), bad, put("b", "two")], 8);
    assert!(matches!(responses.remove(1), Err(Error::Invalid(_))));
    assert_eq!(responses.remove(0).unwrap().sequence, 1);
    assert_eq!(responses.remove(0).unwrap().sequence, 2);
    assert_eq!(
        (
            stats.isolated_batches,
            stats.rejected,
            stats.positions,
            stats.durable_commits
        ),
        (1, 1, 2, 2)
    );
    let (stats, results) = queued(
        &db,
        vec![
            put("a", "one"),
            put("b", "changed"),
            put("read", "no"),
            put("new", "three"),
            put("new", "three"),
            put("new", "wrong"),
            put("last", "four"),
        ],
        8,
    );
    assert_eq!(
        (
            stats.requests,
            stats.replays,
            stats.rejected,
            stats.positions,
            stats.failed
        ),
        (7, 2, 3, 2, 0)
    );
    assert_eq!(results[0].as_ref().unwrap().sequence, 1);
    for i in [1, 2, 5] {
        assert!(matches!(results[i], Err(Error::RequestConflict)));
    }
    assert_eq!(results[3].as_ref().unwrap().sequence, 3);
    assert_eq!(results[4].as_ref().unwrap(), results[3].as_ref().unwrap());
    assert_eq!(results[6].as_ref().unwrap().sequence, 4);
    let store = db.lock().unwrap();
    assert!(store.outcome("bad").unwrap().is_none());
    assert_eq!(store.info().unwrap().head, 4);
    assert_eq!(store.time_progress().unwrap().unwrap().timed, 4);
    assert_eq!(store.text_progress().unwrap().unwrap().versions, 4);
    assert_eq!(
        store
            .audit_page(store.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .transactions,
        4
    );
}

#[test]
fn failed_shared_publication_does_not_resubmit_members() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    let poison = store.poisoned.clone();
    let db = Arc::new(Mutex::new(store));
    poison.store(true, std::sync::atomic::Ordering::Release);
    let (stats, results) = queued(&db, vec![put("a", "one"), put("b", "two")], 8);
    assert_eq!(
        (stats.failed, stats.durable_commits, stats.isolated_batches),
        (2, 0, 0)
    );
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Err(Error::NeedsRecovery)))
    );
}

#[test]
fn failure_after_durable_commit_is_uncertain_for_every_member_and_never_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = Arc::new(Mutex::new(
        Store::create(&path, StoreOptions::default()).unwrap(),
    ));
    let rows: Vec<_> = (1..=8).map(|i| put(&format!("tx{i}"), "value")).collect();
    crate::commit::fail_group_health_after_sync();
    let (stats, replies) = queued(&db, rows.clone(), 8);
    assert_eq!(stats.failed, 8);
    assert_eq!(stats.isolated_batches, 0);
    assert_eq!(stats.replays, 0);
    assert_eq!(stats.positions, 0);
    assert!(matches!(
        db.lock().unwrap().info(),
        Err(Error::NeedsRecovery)
    ));
    assert!(
        replies
            .iter()
            .all(|r| matches!(r, Err(Error::OutcomeUnknown(_))))
    );
    drop(db);
    let mut store = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(store.info().unwrap().head, 8);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(store.commit(row).unwrap().sequence, i as u64 + 1);
    }
    assert_eq!(store.info().unwrap().head, 8);
}
