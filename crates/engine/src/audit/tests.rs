use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use redb::ReadableDatabase;

use crate::schema::read_info;
use crate::{
    CommitRequest, CompressionPolicy, Error, Mutation, Operation, PageLimits, Store, StoreOptions,
};

struct FailedAudit {
    stage: SyncSender<()>,
    failed: Receiver<Error>,
}

impl CompressionPolicy for FailedAudit {
    fn try_compress(&self, _: &[u8]) -> bool {
        self.stage.send(()).unwrap();
        assert!(matches!(
            self.failed.recv_timeout(Duration::from_secs(5)).unwrap(),
            Error::Corrupt("audit: version and index disagree")
        ));
        false
    }
}

fn request(id: &str, entity: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: None,
            operation: Operation::Put {
                payload: "x".repeat(2048),
            },
        }],
    }
}

#[test]
fn corruption_found_concurrently_blocks_a_staged_commit() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::create(temp.path().join("db"), StoreOptions::default()).unwrap();
    store.commit(&request("one", "old")).unwrap();
    let damage = store.begin_write().unwrap();
    damage
        .open_table(crate::schema::HISTORY)
        .unwrap()
        .remove(("old", 1))
        .unwrap();
    damage.commit().unwrap();
    let cut = store.pin(None).unwrap();
    let mut reader = store.audit_reader().unwrap();
    let (stage, started) = sync_channel(1);
    let (bad, failed) = sync_channel(1);
    let worker = std::thread::spawn(move || {
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        let error = reader
            .audit_page(cut, 0, PageLimits::default())
            .unwrap_err();
        bad.send(error).unwrap();
    });
    let write = store.commit_with_policy(&request("two", "new"), &FailedAudit { stage, failed });
    assert!(matches!(write, Err(Error::NeedsRecovery)));
    worker.join().unwrap();
    assert_eq!(read_info(&store.db.begin_read().unwrap()).unwrap().head, 1);
    assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
}
