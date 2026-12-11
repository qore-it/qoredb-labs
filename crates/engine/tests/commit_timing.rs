use qoredb::{
    CommitRequest, CommitTiming, Error, Mutation, Operation, PageLimits, RecoveryMode, Store,
    StoreOptions,
};

fn request(id: &str, operation: Operation) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: "measured".into(),
            event_time: Some(7),
            operation,
        }],
    }
}

#[test]
fn committed_attempt_and_replay_have_distinct_timings_in_both_modes() {
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let options = StoreOptions::default();
        let mut store = Store::create_with_recovery(&path, options, mode).unwrap();
        let put = request(
            "put",
            Operation::Put {
                payload: "a".repeat(2000),
            },
        );
        let mut timing = CommitTiming::default();
        let first = store.commit_with_timing(&put, &mut timing).unwrap();
        assert!(timing.writer_acquire.is_some());
        assert!(timing.durable_commit.is_some());
        let retry = store.commit_with_timing(&put, &mut timing).unwrap();
        assert_eq!(retry.store_id, first.store_id);
        assert_eq!(retry.sequence, first.sequence);
        assert_eq!(retry.events, first.events);
        assert_eq!(timing, CommitTiming::default());
        drop(store);

        let store = Store::open_without_full_repair(&path, options).unwrap();
        let cut = store.pin(None).unwrap();
        let feed = store.feed(cut, 0, PageLimits::default()).unwrap();
        assert_eq!(cut.sequence, 1);
        assert_eq!(feed.items.len(), 1);
        assert_eq!(
            feed.items[0].events[0].operation,
            put.mutations[0].operation
        );
    }
}

#[test]
fn a_refused_staged_attempt_cannot_report_durable_commit_time() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::create(temp.path().join("db"), StoreOptions::default()).unwrap();
    let restore = request(
        "restore",
        Operation::Restore {
            payload: "not deleted".into(),
        },
    );
    let mut timing = CommitTiming::default();
    assert!(matches!(
        store.commit_with_timing(&restore, &mut timing),
        Err(Error::Invalid(
            "restore requires a currently deleted entity"
        ))
    ));
    assert!(timing.writer_acquire.is_some());
    assert!(timing.durable_commit.is_none());
    assert_eq!(store.info().unwrap().head, 0);

    let invalid = CommitRequest {
        request_id: "empty".into(),
        mutations: vec![],
    };
    assert!(matches!(
        store.commit_with_timing(&invalid, &mut timing),
        Err(Error::Invalid(_))
    ));
    assert_eq!(timing, CommitTiming::default());
}
