use std::path::Path;

use crate::{PageLimits, RecoveryMode, SearchOptions, Selector, Store};

use super::support::{self, Scenario, assert_aborted, child_context, spawn};

fn seed(root: &Path) {
    let mut store = Store::create(root, support::options()).expect("create seeded store");
    store
        .commit(&support::base_request())
        .expect("seed base transaction");
}

fn history_len(store: &Store, entity: &str) -> usize {
    store
        .history(store.pin(None).unwrap(), entity, 0, PageLimits::default())
        .unwrap()
        .items
        .len()
}

#[test]
fn grouped_abort_before_sync_publishes_nothing() {
    if let Some((scenario, root)) = child_context() {
        support::run_child(scenario, &root);
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("store");
    seed(&root);
    let before = support::open(&root).info().unwrap();
    let (status, log) = spawn(
        "commit::series::tests::crash::grouped_abort_before_sync_publishes_nothing",
        &root,
        Scenario::Grouped,
    );
    assert_aborted(status, &log);

    let mut store = support::open(&root);
    let cut = store.pin(None).unwrap();
    assert_eq!(
        cut.sequence, before.head,
        "the grouped run must not publish"
    );
    assert_eq!(store.info().unwrap(), before);
    assert!(
        store
            .point(cut, "alpha", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .feed(cut, before.head, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );
    let requests = support::series_requests();
    assert_eq!(
        store.commit(&requests[0]).unwrap().sequence,
        before.head + 1
    );
}

#[test]
fn indexed_group_recovers_before_and_after_sync_before_any_reply() {
    if let Some((scenario, root)) = child_context() {
        support::run_child(scenario, &root);
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for scenario in [
            Scenario::Grouped,
            Scenario::AfterGroup,
            Scenario::Joining,
            Scenario::AfterJoin,
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("db");
            let mut db = Store::create_with_recovery(&root, support::options(), mode).unwrap();
            db.commit(&support::base_request()).unwrap();
            db.index_text(None).unwrap();
            db.subscribe("worker", 1).unwrap();
            drop(db);
            let (status, log) = spawn(
                "commit::series::tests::crash::indexed_group_recovers_before_and_after_sync_before_any_reply",
                &root,
                scenario,
            );
            assert_aborted(status, &log);
            let mut db = support::open(&root);
            let committed = matches!(scenario, Scenario::AfterGroup | Scenario::AfterJoin);
            let head = if committed { 5 } else { 1 };
            assert_eq!(db.info().unwrap().head, head);
            assert_eq!(db.text_progress().unwrap().unwrap().through, head);
            assert_eq!(db.time_progress().unwrap().unwrap().through, head);
            let consumer = db.subscriber("worker").unwrap();
            let delivered = consumer.poll(PageLimits::default()).unwrap();
            assert_eq!(delivered.items.len() as u64, head - 1);
            let requests = support::series_requests();
            for request in &requests {
                assert_eq!(
                    db.outcome(&request.request_id).unwrap().is_some(),
                    committed
                );
            }
            for (i, request) in requests.iter().enumerate() {
                let expected = i as u64 + 2;
                let receipt = db.commit(request).unwrap();
                assert_eq!(receipt.sequence, expected);
                let cut = db.pin(Some(expected)).unwrap();
                assert_eq!(
                    db.feed(cut, expected - 1, PageLimits::default())
                        .unwrap()
                        .items[0]
                        .request_id,
                    request.request_id
                );
            }
            let at = db.pin(Some(3)).unwrap();
            assert_eq!(
                db.search(at, "a2", &SearchOptions::default())
                    .unwrap()
                    .total_hits,
                1
            );
            assert!(
                db.point(db.pin(Some(4)).unwrap(), "alpha", Selector::Latest)
                    .unwrap()
                    .unwrap()
                    .operation
                    .is_deleted()
            );
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
                    .unwrap()
                    .transactions,
                5
            );
            assert_eq!(consumer.poll(PageLimits::default()).unwrap().items.len(), 4);
        }
    }
}

#[test]
fn serial_abort_after_second_commit_keeps_the_prefix() {
    if let Some((scenario, root)) = child_context() {
        support::run_child(scenario, &root);
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("store");
    seed(&root);
    let before = support::open(&root).info().unwrap();
    let (status, log) = spawn(
        "commit::series::tests::crash::serial_abort_after_second_commit_keeps_the_prefix",
        &root,
        Scenario::Scalar,
    );
    assert_aborted(status, &log);

    let mut store = support::open(&root);
    let cut = store.pin(None).unwrap();
    let requests = support::series_requests();
    assert_eq!(cut.sequence, before.head + 2);
    let info = store.info().unwrap();
    assert_eq!(info.head, before.head + 2);
    assert_eq!(info.events, before.events + 4);
    assert_eq!(
        super::payload(
            &store
                .point(cut, "alpha", Selector::Latest)
                .unwrap()
                .unwrap()
        ),
        "a2"
    );
    let tie = store
        .point(cut, "tie", Selector::EventTime(7))
        .unwrap()
        .unwrap();
    assert_eq!(super::payload(&tie), "t2");
    assert!(
        store
            .point(cut, "beta", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert_eq!(history_len(&store, "alpha"), 2);
    assert_eq!(
        store
            .feed(cut, before.head, PageLimits::default())
            .unwrap()
            .items
            .len(),
        2
    );
    assert!(
        store
            .feed(cut, cut.sequence, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );

    assert_eq!(
        store.commit(&requests[0]).unwrap().sequence,
        before.head + 1
    );
    assert_eq!(
        store.commit(&requests[1]).unwrap().sequence,
        before.head + 2
    );
    assert_eq!(
        store.commit(&requests[2]).unwrap().sequence,
        before.head + 3
    );
}
