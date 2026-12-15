use super::*;
use crate::{
    CommitRequest, Mutation, Operation, PageLimits, RangeQuery, RangeSelector, Selector, Store,
    StoreOptions,
};

fn put(key: &str, time: Option<i64>) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: time,
        operation: Operation::Put {
            payload: key.into(),
        },
    }
}

fn seed() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "first".into(),
            mutations: vec![put("k", Some(5)), put("other", None)],
        })
        .unwrap();
    store
        .commit(&CommitRequest {
            request_id: "delete".into(),
            mutations: vec![Mutation {
                operation: Operation::Delete {
                    reason: "private".into(),
                },
                ..put("k", Some(5))
            }],
        })
        .unwrap();
    (tmp, store)
}

fn state() -> RangeQuery {
    RangeQuery {
        selector: RangeSelector::One(Selector::EventTime(5)),
        ..RangeQuery::default()
    }
}

#[test]
fn missing_or_misdirected_deletion_cannot_expose_the_predecessor() {
    for damage in ["time", "recorded", "wrong ordinal", "legacy time"] {
        let (_tmp, store) = seed();
        let cut = store.pin(None).unwrap();
        let tx = store.begin_write().unwrap();
        match damage {
            "recorded" => {
                tx.open_table(HISTORY).unwrap().remove(("k", 2)).unwrap();
            }
            "wrong ordinal" => {
                tx.open_table(TIME).unwrap().insert(("k", 5, 2), 1).unwrap();
            }
            _ => {
                tx.open_table(TIME).unwrap().remove(("k", 5, 2)).unwrap();
                if damage == "legacy time" {
                    tx.open_table(METADATA).unwrap().remove(TIMED_KEY).unwrap();
                }
            }
        }
        tx.commit().unwrap();
        assert!(
            matches!(
                store.query_range(&cut.into(), &state(), None, PageLimits::default()),
                Err(Error::Corrupt(_))
            ),
            "{damage}"
        );
        assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn missing_event_time_entry_stops_point_read_write_or_reopen() {
    for action in ["read", "write", "open"] {
        let (tmp, mut store) = seed();
        let cut = store.pin(None).unwrap();
        let tx = store.begin_write().unwrap();
        tx.open_table(TIME).unwrap().remove(("k", 5, 2)).unwrap();
        tx.commit().unwrap();
        let result = match action {
            "read" => store.point(cut, "k", Selector::EventTime(5)).map(|_| ()),
            "write" => store
                .commit(&CommitRequest {
                    request_id: "more".into(),
                    mutations: vec![put("k", Some(9))],
                })
                .map(|_| ()),
            _ => {
                drop(store);
                Store::open(tmp.path().join("db"), StoreOptions::default()).map(|_| ())
            }
        };
        assert!(
            matches!(result, Err(Error::Corrupt(_))),
            "{action}: {result:?}"
        );
    }
}

#[test]
fn mixed_legacy_history_charges_verification_and_does_not_trust_stale_counts() {
    for stale in [true, false] {
        let (tmp, mut store) = seed();
        let cut = store.pin(None).unwrap();
        let page = store
            .query_range(&cut.into(), &state(), None, PageLimits::default())
            .unwrap();
        assert!(page.items.is_empty());
        assert_eq!(page.verified_versions, 0);
        let tx = store.begin_write().unwrap();
        if stale {
            let old = Coverage {
                id: cut.store_id,
                through: 1,
                timed: 1,
            };
            tx.open_table(METADATA)
                .unwrap()
                .insert(TIMED_KEY, old.encode().unwrap().as_slice())
                .unwrap();
        } else {
            tx.open_table(METADATA).unwrap().remove(TIMED_KEY).unwrap();
        }
        tx.commit().unwrap();
        let request = CommitRequest {
            request_id: "late".into(),
            mutations: vec![put("k", Some(i64::MIN))],
        };
        store.commit(&request).unwrap();
        drop(store);
        let mut store = Store::open(tmp.path().join("db"), StoreOptions::default()).unwrap();
        assert_eq!(store.commit(&request).unwrap().sequence, 3);
        let head = store.pin(None).unwrap();
        assert!(
            store
                .point(head, "k", Selector::EventTime(5))
                .unwrap()
                .unwrap()
                .operation
                .is_deleted()
        );
        let current = store
            .query_range(&head.into(), &state(), None, PageLimits::default())
            .unwrap();
        assert!(current.items.is_empty());
        assert_eq!(current.verified_versions, 4);
        assert!(current.decoded_bytes > page.decoded_bytes);
        let query = RangeQuery {
            selector: RangeSelector::EventChanges {
                start: i64::MIN,
                end: 6,
            },
            prefix: Some("k".into()),
            ..RangeQuery::default()
        };
        let changes = store
            .query_range(&head.into(), &query, None, PageLimits::default())
            .unwrap();
        assert_eq!(changes.verified_versions, 3);
        assert_eq!(
            changes
                .items
                .iter()
                .map(|v| v.version.id.transaction)
                .collect::<Vec<_>>(),
            [3, 1, 2]
        );
        assert!(changes.next.is_none());
    }
}

#[test]
fn pinned_time_seek_skips_a_whole_invisible_tie_without_loading_it() {
    let (_tmp, mut store) = seed();
    let cut = store.pin(Some(1)).unwrap();
    for i in 0..9 {
        store
            .commit(&CommitRequest {
                request_id: format!("update/{i}"),
                mutations: vec![put("k", Some(5))],
            })
            .unwrap();
    }
    let q = RangeQuery {
        selector: RangeSelector::One(Selector::EventTime(i64::MAX)),
        ..state()
    };
    let page = store
        .query_range(&cut.into(), &q, None, PageLimits::default())
        .unwrap();
    assert_eq!(page.skipped, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].version.id.transaction, 1);
    assert_eq!(
        page.decoded_bytes,
        store
            .feed(cut, 0, PageLimits::default())
            .unwrap()
            .decoded_bytes
    );
}

fn forget_marker(store: &Store) {
    let tx = store.begin_write().unwrap();
    tx.open_table(METADATA).unwrap().remove(TIMED_KEY).unwrap();
    tx.commit().unwrap();
}

#[test]
fn detached_verification_can_race_a_new_write_but_not_replace_a_newer_marker() {
    let (_tmp, mut db) = seed();
    forget_marker(&db);
    let prepared = TimeBatch::prepare(&db, PageLimits::default())
        .unwrap()
        .unwrap();
    assert_eq!(prepared.transactions(), 2);
    db.commit(&CommitRequest {
        request_id: "after-read".into(),
        mutations: vec![put("new", None)],
    })
    .unwrap();
    prepared.install(&mut db).unwrap();
    assert_eq!(
        db.time_progress().unwrap(),
        Some(TimeProgress {
            head: 3,
            through: 2,
            timed: 2,
            complete: false
        })
    );
    let stale = TimeBatch::prepare(&db, PageLimits::default())
        .unwrap()
        .unwrap();
    let done = db.verify_time_index(None).unwrap();
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.time_progress().unwrap(), Some(done));
    assert!(done.complete);
}

#[test]
fn managed_service_resumes_both_prefixes_and_never_repairs_missing_rows() {
    use crate::service::{Client, MaintenanceMode, MaintenanceOptions, Server, ServerOptions};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    for damaged in [false, true] {
        let (tmp, mut store) = seed();
        forget_marker(&store);
        store.index_text(Some(1)).unwrap();
        if damaged {
            let tx = store.begin_write().unwrap();
            tx.open_table(TIME).unwrap().remove(("k", 5, 2)).unwrap();
            tx.commit().unwrap();
        }
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = tmp.path().join("q.sock");
        let options = MaintenanceOptions {
            mode: MaintenanceMode::Auto,
            rows: 1,
            interval_ms: 5,
        };
        let service =
            Server::bind_managed(store, &path, ServerOptions::default(), 1, options).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || tx.send(service.run()).unwrap());
        if !damaged {
            let mut client = Client::connect_with_timeout(&path, Duration::from_secs(5)).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            let result = loop {
                let status = client.maintenance().unwrap();
                assert!(status.time_batches.abs_diff(status.text_batches) <= 1);
                if !status.time_pending && !status.text_pending {
                    break status;
                }
                assert!(Instant::now() < until);
                std::thread::park_timeout(Duration::from_millis(2));
            };
            assert_eq!((result.time_transactions, result.text_transactions), (2, 1));
            assert_eq!((result.time_batches, result.text_batches), (2, 1));
            assert_eq!(result.time.unwrap().timed, 2);
            assert_eq!(result.text.unwrap().versions, 3);
            assert_eq!(result.max_batch_transactions, 1);
            client.shutdown().unwrap();
        }
        let exit = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        worker.join().unwrap();
        assert_eq!(exit.is_err(), damaged);
        let db = Store::open(tmp.path().join("db"), StoreOptions::default()).unwrap();
        let progress = db.time_progress().unwrap().unwrap();
        assert_eq!(progress.complete, !damaged);
        assert_eq!(progress.through, if damaged { 1 } else { 2 });
        assert_eq!(db.info().unwrap().head, 2);
        if damaged {
            assert!(matches!(
                db.point(db.pin(None).unwrap(), "k", Selector::EventTime(5)),
                Err(Error::Corrupt(_))
            ));
        }
    }
}

#[test]
fn legacy_coverage_resumes_without_advancing_business_history() {
    let (tmp, mut db) = seed();
    forget_marker(&db);
    assert_eq!(db.time_progress().unwrap(), None);
    let cut = db.pin(None).unwrap();
    assert!(matches!(
        db.verify_time_index(Some(0)),
        Err(Error::Invalid(_))
    ));
    let progress = db.verify_time_index(Some(1)).unwrap();
    assert_eq!(
        progress,
        TimeProgress {
            through: 1,
            head: 2,
            timed: 1,
            complete: false
        }
    );
    assert_eq!(db.pin(None).unwrap(), cut);
    let query = RangeQuery {
        selector: RangeSelector::EventChanges { start: 4, end: 6 },
        ..RangeQuery::default()
    };
    let first = db
        .query_range(
            &cut.into(),
            &query,
            None,
            PageLimits {
                rows: 1,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert!(first.verified_versions >= 2);
    assert_eq!(first.items[0].version.id.transaction, 1);
    let token = first.next.unwrap();
    drop(db);
    let mut db = Store::open(tmp.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(db.time_progress().unwrap(), Some(progress));
    db.commit(&CommitRequest {
        request_id: "untimed".into(),
        mutations: vec![put("extra", None)],
    })
    .unwrap();
    assert_eq!(db.time_progress().unwrap().unwrap().through, 1);
    let before = db.info().unwrap();
    let done = db.verify_time_index(None).unwrap();
    assert_eq!(
        done,
        TimeProgress {
            through: 3,
            head: 3,
            timed: 2,
            complete: true
        }
    );
    assert_eq!(db.verify_time_index(Some(1)).unwrap(), done);
    assert_eq!(db.info().unwrap(), before);
    let next = db
        .query_range(&cut.into(), &query, Some(&token), PageLimits::default())
        .unwrap();
    assert_eq!(next.verified_versions, 0);
    assert_eq!(next.items.len(), 1);
    assert!(next.items[0].version.operation.is_deleted());
    assert_eq!(next.next, None);
    db.commit(&CommitRequest {
        request_id: "new".into(),
        mutations: vec![put("extra", Some(1))],
    })
    .unwrap();
    assert_eq!(
        db.time_progress().unwrap().unwrap(),
        TimeProgress {
            through: 4,
            head: 4,
            timed: 3,
            complete: true
        }
    );
}

#[test]
fn verification_does_not_certify_a_gap_wrong_ordinal_or_extra_entry() {
    for damage in ["gap", "ordinal", "extra", "history"] {
        let (tmp, mut db) = seed();
        forget_marker(&db);
        let partial = db.verify_time_index(Some(1)).unwrap();
        let tx = db.begin_write().unwrap();
        match damage {
            "gap" => {
                tx.open_table(TIME).unwrap().remove(("k", 5, 2)).unwrap();
            }
            "ordinal" => {
                tx.open_table(TIME).unwrap().insert(("k", 5, 2), 1).unwrap();
            }
            "extra" => {
                tx.open_table(TIME)
                    .unwrap()
                    .insert(("other", 8, 1), 1)
                    .unwrap();
            }
            _ => {
                tx.open_table(HISTORY).unwrap().insert(("k", 2), 1).unwrap();
            }
        }
        tx.commit().unwrap();
        assert!(
            matches!(db.verify_time_index(None), Err(Error::Corrupt(_))),
            "{damage}"
        );
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        drop(db);
        let reopened = Store::open(tmp.path().join("db"), StoreOptions::default()).unwrap();
        assert_eq!(reopened.time_progress().unwrap(), Some(partial));
    }
}
