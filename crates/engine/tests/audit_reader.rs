use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use qoredb::{
    AuditPage, CommitRequest, CompressionPolicy, Cut, Error, Mutation, Operation, PageLimits,
    Result, Store, StoreId, StoreOptions,
};

fn request(id: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: "account".into(),
            event_time: Some(10),
            operation: Operation::Put {
                payload: "payload".repeat(512),
            },
        }],
    }
}

struct WaitForAudit {
    stage: SyncSender<()>,
    verified: Receiver<Result<AuditPage>>,
}

impl CompressionPolicy for WaitForAudit {
    fn try_compress(&self, _: &[u8]) -> bool {
        self.stage.send(()).unwrap();
        let page = self
            .verified
            .recv_timeout(Duration::from_secs(5))
            .expect("pinned audit should complete while the write is staged")
            .unwrap();
        assert_eq!(page.transactions, 1);
        assert_eq!(page.events, 1);
        assert_eq!(page.cut.sequence, 1);
        assert!(page.next.is_none());
        false
    }
}

#[test]
fn read_lease_verifies_only_the_pinned_cut_during_an_active_write() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::create(temp.path().join("db"), StoreOptions::default()).unwrap();
    store.commit(&request("one")).unwrap();
    let cut = store.pin(None).unwrap();
    let mut reader = store.audit_reader().unwrap();
    let outsider = Cut {
        store_id: StoreId([0; 16]),
        sequence: cut.sequence,
    };
    assert!(matches!(
        reader.audit_page(outsider, 0, PageLimits::default()),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(store.audit_reader(), Err(Error::Limit(_))));
    let (stage, started) = sync_channel(1);
    let (done, verified) = sync_channel(1);
    let worker = std::thread::spawn(move || {
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        done.send(reader.audit_page(cut, 0, PageLimits::default()))
            .unwrap();
        reader
    });
    let receipt = store
        .commit_with_policy(&request("two"), &WaitForAudit { stage, verified })
        .unwrap();
    assert_eq!(receipt.sequence, 2);
    let mut reader = worker.join().unwrap();
    let full = store.pin(None).unwrap();
    let next = reader
        .audit_page(full, cut.sequence, PageLimits::default())
        .unwrap();
    assert_eq!(
        next,
        store
            .audit_page(full, cut.sequence, PageLimits::default())
            .unwrap()
    );
    assert_eq!(next.transactions, 1);
    drop(reader);
    assert!(store.audit_reader().is_ok());
}

#[test]
fn idle_audit_lease_does_not_keep_the_authority_open() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("db");
    let options = StoreOptions::default();
    let store = Store::create(&root, options).unwrap();
    let cut = store.pin(None).unwrap();
    let mut idle = store.audit_reader().unwrap();
    drop(store);
    let reopened = Store::open_without_full_repair(&root, options).unwrap();
    assert!(matches!(
        idle.audit_page(cut, 0, PageLimits::default()),
        Err(Error::Invalid("audit source is closed"))
    ));
    assert_eq!(reopened.pin(None).unwrap(), cut);
}
