use super::*;
use crate::{CommitRequest, Mutation, Operation, PageLimits};

#[test]
fn old_catalog_snapshot_survives_relocation() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("store");
    let mut store = create(&root, StoreOptions::default(), RecoveryMode::Scan).unwrap();
    let receipt = store
        .commit(&CommitRequest {
            request_id: "move-under-pinned-reader".into(),
            mutations: ["alpha", "beta"]
                .into_iter()
                .map(|entity| Mutation {
                    entity: entity.into(),
                    event_time: Some(5),
                    operation: Operation::Put {
                        payload: format!("{entity} payload"),
                    },
                })
                .collect(),
        })
        .unwrap();
    let cut = store.pin(None).unwrap();
    let old = crate::read::snapshot_at(&store.db, cut).unwrap();
    let extents = Arc::clone(store.extents.as_ref().unwrap());
    let old_frames = old.open_table(FRAMES).unwrap();
    assert!(relocate(&mut store, receipt.sequence, Unit::Odd).unwrap());
    let old_raw = old_frames.get(receipt.sequence).unwrap().unwrap();
    let locator = Locator::parse(old_raw.value()).unwrap();
    assert!(!locator.pieces[Unit::Odd.index()].unwrap().relocated);
    let new = crate::read::snapshot_at(&store.db, cut).unwrap();
    let new_frames = new.open_table(FRAMES).unwrap();
    let new_raw = new_frames.get(receipt.sequence).unwrap().unwrap();
    let locator = Locator::parse(new_raw.value()).unwrap();
    assert!(locator.pieces[Unit::Odd.index()].unwrap().relocated);
    let pinned =
        crate::read::feed_snapshot(&old, Some(&extents), None, cut, 0, PageLimits::default())
            .unwrap();
    let current = store.feed(cut, 0, PageLimits::default()).unwrap();
    assert_eq!(pinned.items, current.items);
    assert_eq!(pinned.items[0].request_id, "move-under-pinned-reader");
    assert_eq!(pinned.items[0].events.len(), 2);
}

#[test]
fn audit_lease_checks_compressed_and_plain_fragments() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("store");
    let mut store = create(
        &root,
        StoreOptions::default(),
        RecoveryMode::AllocatorSnapshot,
    )
    .unwrap();
    let large = "generated-payload/".repeat(4096);
    store
        .commit(&CommitRequest {
            request_id: "mixed-fragment-codecs".into(),
            mutations: vec![
                Mutation {
                    entity: "alpha".into(),
                    event_time: None,
                    operation: Operation::Put {
                        payload: large.clone(),
                    },
                },
                Mutation {
                    entity: "beta".into(),
                    event_time: None,
                    operation: Operation::Put {
                        payload: "short".into(),
                    },
                },
            ],
        })
        .unwrap();
    assert!(store.info().unwrap().stored_frame_bytes < large.len() as u64);
    let cut = store.pin(None).unwrap();
    let mut lease = store.audit_reader().unwrap();
    assert!(relocate(&mut store, 1, Unit::Even).unwrap());
    let page = lease.audit_page(cut, 0, PageLimits::default()).unwrap();
    assert_eq!(
        page,
        store.audit_page(cut, 0, PageLimits::default()).unwrap()
    );
    assert_eq!(page.transactions, 1);
    assert_eq!(page.events, 2);
    assert_eq!(page.logical_payload_bytes, large.len() as u64 + 5);
    assert_eq!(page.next, None);
}

#[test]
fn new_tombstone_links_to_packed_history() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("store");
    let mut store = create(&root, StoreOptions::default(), RecoveryMode::Scan).unwrap();
    let put = |request: &str, entity: &str, payload: &str| CommitRequest {
        request_id: request.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: None,
            operation: Operation::Put {
                payload: payload.into(),
            },
        }],
    };
    store.commit(&put("first", "alpha", "first")).unwrap();
    let prior = store.commit(&put("second", "alpha", "prior")).unwrap();
    store.commit(&put("tail", "beta", "tail")).unwrap();
    assert!(seal(&mut store, 1, 2, Unit::Odd).unwrap());
    store
        .commit(&CommitRequest {
            request_id: "remove".into(),
            mutations: vec![Mutation {
                entity: "alpha".into(),
                event_time: None,
                operation: Operation::Delete {
                    reason: "testing sealed history".into(),
                },
            }],
        })
        .unwrap();
    let (marker, content) = store
        .deleted_content(store.pin(None).unwrap(), "alpha")
        .unwrap()
        .unwrap();
    let content = content.unwrap();
    assert_eq!(marker.prior_live, Some(content.id));
    assert_eq!(content.id.transaction, prior.sequence);
    assert_eq!(content.operation.payload(), Some("prior"));
    assert_eq!(
        store.commit(&put("second", "alpha", "prior")).unwrap(),
        prior
    );
}
