use redb::ReadableTable;

use super::*;
use crate::schema::FRAMES;
use crate::{CommitRequest, Mutation, Operation, StoreOptions};

fn populated() -> (tempfile::TempDir, Store) {
    let parent = tempfile::tempdir().unwrap();
    let mut store = Store::create(parent.path().join("db"), StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "request".into(),
            mutations: vec![
                Mutation {
                    entity: "key".into(),
                    event_time: Some(5),
                    operation: Operation::Put {
                        payload: "value".into(),
                    },
                },
                Mutation {
                    entity: "sibling".into(),
                    event_time: None,
                    operation: Operation::Put {
                        payload: "sibling-payload".into(),
                    },
                },
            ],
        })
        .unwrap();
    (parent, store)
}

#[test]
fn missing_index_entry_is_not_absence_when_other_metadata_names_it() {
    let (_tmp, store) = populated();
    let tx = store.begin_write().unwrap();
    tx.open_table(HISTORY).unwrap().remove(("key", 1)).unwrap();
    tx.commit().unwrap();
    let cut = store.pin(None).unwrap();
    assert!(matches!(
        store.point(cut, "key", Selector::Latest),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn ignoring_an_unselected_sibling_cannot_hide_a_bad_frame() {
    let (_tmp, store) = populated();
    let tx = store.begin_write().unwrap();
    {
        let mut table = tx.open_table(FRAMES).unwrap();
        let mut frame = table.get(1).unwrap().unwrap().value().to_vec();
        let payload = b"sibling-payload";
        let offset = frame
            .windows(payload.len())
            .position(|part| part == payload)
            .unwrap();
        frame[offset] ^= 1;
        table.insert(1, frame.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    let cut = store.pin(None).unwrap();
    assert!(matches!(
        store.point(cut, "key", Selector::Latest),
        Err(Error::Corrupt("transaction checksum mismatch"))
    ));
}
