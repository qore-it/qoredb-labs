use qoredb::two_unit::checkpoint::{CheckpointStore, fused::FusedStore};
use qoredb::{CommitRequest, Error, Mutation, Operation, Selector, Store, StoreOptions};

const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};

fn request(id: &str, payload: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: ["alpha", "beta"]
            .into_iter()
            .map(|entity| Mutation {
                entity: entity.into(),
                event_time: None,
                operation: Operation::Put {
                    payload: payload.into(),
                },
            })
            .collect(),
    }
}

#[test]
fn fused_format_is_explicit_and_keeps_public_cuts_across_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let normal = tmp.path().join("checkpoint");
    drop(CheckpointStore::create(&normal, OPTIONS).unwrap());
    assert!(FusedStore::open(&normal, OPTIONS).is_err());
    assert!(!normal.join("commit.lane").exists());

    let root = tmp.path().join("fused");
    let mut fused = FusedStore::create(&root, OPTIONS).unwrap();
    let first = request("first", "before");
    let second = request("second", "after");
    let receipts = fused.commit_pair(&first, &second).unwrap();
    let old = fused.pin(Some(receipts[0].sequence)).unwrap();
    drop(fused);

    assert!(Store::open(&root, OPTIONS).is_err());
    assert!(CheckpointStore::open(&root, OPTIONS).is_err());
    assert!(!root.join("root.state").exists());
    let mut fused = FusedStore::open(&root, OPTIONS).unwrap();
    let head = fused.pin(None).unwrap();
    for entity in ["alpha", "beta"] {
        let before = fused.point(old, entity, Selector::Latest).unwrap().unwrap();
        let after = fused
            .point(head, entity, Selector::Latest)
            .unwrap()
            .unwrap();
        assert_eq!(before.operation.payload(), Some("before"));
        assert_eq!(after.operation.payload(), Some("after"));
    }
    assert_eq!(fused.commit_pair(&first, &second).unwrap(), receipts);
}

#[test]
fn failed_second_decision_does_not_publish_the_first() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("fused");
    let mut fused = FusedStore::create(&root, OPTIONS).unwrap();
    let first = request("first", "before");
    let second = CommitRequest {
        request_id: "invalid-restore".into(),
        mutations: vec![Mutation {
            entity: "alpha".into(),
            event_time: None,
            operation: Operation::Restore {
                payload: "not deleted".into(),
            },
        }],
    };
    let lane = root.join("commit.lane");
    let before = std::fs::read(&lane).unwrap();
    assert!(matches!(
        fused.commit_pair(&first, &second),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(fused.info(), Err(Error::NeedsRecovery)));
    assert_eq!(std::fs::read(&lane).unwrap(), before);
    drop(fused);

    let mut fused = FusedStore::open(&root, OPTIONS).unwrap();
    assert_eq!(fused.info().unwrap().head, 0);
    assert_eq!(fused.commit(&first).unwrap().sequence, 1);
}
