use qoredb::two_unit::checkpoint::fused::FusedStore;
use qoredb::{CommitRequest, Mutation, Operation, Selector, StoreOptions};

const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};

fn request(index: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("indexed-{index}"),
        mutations: ["alpha", "beta"]
            .into_iter()
            .map(|entity| Mutation {
                entity: entity.into(),
                event_time: Some(index as i64),
                operation: Operation::Put {
                    payload: format!("value-{index}"),
                },
            })
            .collect(),
    }
}

#[test]
fn rebuilding_after_checkpoint_loss_does_not_depend_on_the_lost_generation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("indexed");
    let mut store = FusedStore::create_indexed(&root, OPTIONS).unwrap();
    let first = store.commit_pair(&request(1), &request(2)).unwrap();
    let old_cut = store.pin(None).unwrap();
    store.checkpoint().unwrap();
    let middle = store.commit_pair(&request(3), &request(4)).unwrap();
    store.checkpoint().unwrap();
    let tail = store.commit_pair(&request(5), &request(6)).unwrap();
    let removed = root.join(format!(
        "checkpoint-{:020}.qdb",
        store.recovery_work().newest_generation
    ));
    drop(store);
    std::fs::remove_file(&removed).unwrap();

    let mut store = FusedStore::open(&root, OPTIONS).unwrap();
    assert_eq!(store.recovery_work().replayed_records, 4);
    assert_eq!(store.commit_pair(&request(3), &request(4)).unwrap(), middle);
    assert_eq!(store.commit_pair(&request(5), &request(6)).unwrap(), tail);
    store.checkpoint().unwrap();
    assert!(store.checkpoint_work().unwrap().changed_pages > 0);
    let last = store.commit_pair(&request(7), &request(8)).unwrap();
    store.checkpoint().unwrap();
    let rebuilt = root.join(format!(
        "checkpoint-{:020}.qdb",
        store.recovery_work().newest_generation
    ));
    drop(store);
    std::fs::remove_file(rebuilt).unwrap();

    let mut store = FusedStore::open(&root, OPTIONS).unwrap();
    assert_eq!(store.info().unwrap().head, 8);
    assert_eq!(store.recovery_work().replayed_records, 2);
    assert_eq!(store.commit_pair(&request(1), &request(2)).unwrap(), first);
    assert_eq!(store.commit_pair(&request(7), &request(8)).unwrap(), last);
    for entity in ["alpha", "beta"] {
        let version = store
            .point(old_cut, entity, Selector::Latest)
            .unwrap()
            .expect("recovered pinned value");
        assert_eq!(version.operation.payload(), Some("value-2"));
    }
    assert!(!removed.exists());
}
