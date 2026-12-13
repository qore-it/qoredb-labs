use std::path::Path;

use crate::{PageLimits, Selector, Store};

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
