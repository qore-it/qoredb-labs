use super::*;
use crate::{CommitRequest, Mutation, Operation, PageLimits, StoreOptions};
use redb::TableDefinition;
use std::fs;
use std::os::unix::process::ExitStatusExt;

fn row(n: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("p{n}"),
        mutations: vec![Mutation {
            entity: "part".into(),
            event_time: Some(n as i64),
            operation: Operation::Put {
                payload: format!("ref {n}"),
            },
        }],
    }
}

fn sparse(root: &Path, mode: RecoveryMode) -> Store {
    let mut store = Store::create_with_recovery(root, StoreOptions::default(), mode).unwrap();
    let scratch: TableDefinition<u64, &[u8]> = TableDefinition::new("spare");
    let tx = store.begin_write().unwrap();
    {
        let mut data = tx.open_table(scratch).unwrap();
        for i in 0..96 {
            data.insert(i, &[0u8; 3500][..]).unwrap();
        }
    }
    tx.commit().unwrap();
    for i in 1..=12 {
        store.commit(&row(i)).unwrap();
    }
    let tx = store.begin_write().unwrap();
    assert!(tx.delete_table(scratch).unwrap());
    tx.commit().unwrap();
    for i in 13..=16 {
        store.commit(&row(i)).unwrap();
    }
    store
}

#[test]
fn packing_requires_material_unoccupied_space_and_the_original_file() {
    assert!(!worth_packing(MAX_CATALOG, 1800, 4096));
    assert!(worth_packing(MAX_CATALOG, 1790, 4096));
    assert!(!worth_packing(2 * MIN_FREE, 31, 4096));
    assert!(worth_packing(2 * MIN_FREE, 30, 4096));
    assert!(!worth_packing(MAX_CATALOG, u64::MAX, 4096));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join(STORE_FILE);
    let file = fs::File::create(&path).unwrap();
    let hint = Catalog::observe(root).unwrap();
    assert_eq!(hint.eligible_len(), None);
    file.set_len(MAX_CATALOG).unwrap();
    assert_eq!(hint.eligible_len(), Some(MAX_CATALOG));
    file.set_len(MAX_CATALOG + 1).unwrap();
    assert_eq!(hint.eligible_len(), None);
    fs::rename(&path, root.join("old")).unwrap();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_CATALOG)
        .unwrap();
    assert_eq!(hint.eligible_len(), None);
}

#[test]
fn only_an_exclusive_healthy_scan_store_can_pack() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = sparse(&dir.path().join("db"), RecoveryMode::Scan);
    let other = store.db.clone();
    assert!(!store.trim_after_drain().unwrap());
    drop(other);
    let pin = store.pin(None).unwrap();
    let before = store.feed(pin, 0, PageLimits::default()).unwrap().items;
    let bytes = store.catalog.as_ref().unwrap().eligible_len().unwrap();
    assert!(store.trim_after_drain().unwrap());
    assert_eq!(
        store.feed(pin, 0, PageLimits::default()).unwrap().items,
        before
    );
    store.poisoned.store(true, Ordering::Release);
    assert!(!store.trim_after_drain().unwrap());
    drop(store);
    let path = dir.path().join("db");
    assert!(path.join(STORE_FILE).metadata().unwrap().len() + MIN_FREE <= bytes);
    let mut store = Store::open_without_full_repair(&path, Default::default()).unwrap();
    assert_eq!(store.commit(&row(4)).unwrap().sequence, 4);
    assert_eq!(
        store.feed(pin, 0, PageLimits::default()).unwrap().items,
        before
    );
    let mut quick = sparse(&dir.path().join("quick"), RecoveryMode::AllocatorSnapshot);
    assert!(!quick.trim_after_drain().unwrap());
}

#[test]
fn matched_service_close_can_keep_the_same_file_slack_for_reuse() {
    use crate::service::{Client, Server};
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let base = dir.path().join("source");
    let socket = dir.path().join("service.sock");
    let store = sparse(&base, RecoveryMode::Scan);
    let info = store.info().unwrap();
    drop(store);
    let close = |name: &str, trim: bool| {
        let root = dir.path().join(name);
        fs::create_dir(&root).unwrap();
        let file = root.join(STORE_FILE);
        fs::copy(base.join(STORE_FILE), &file).unwrap();
        let store = Store::open_without_full_repair(&root, Default::default()).unwrap();
        let server = Server::bind_grouped(store, &socket, Default::default(), 8).unwrap();
        let server = if trim {
            server
        } else {
            server.without_catalog_trim()
        };
        let handle = std::thread::spawn(move || server.run());
        let mut client = Client::connect(&socket).unwrap();
        assert_eq!(client.info().unwrap(), info);
        client.shutdown().unwrap();
        handle.join().unwrap().unwrap();
        let len = file.metadata().unwrap().len();
        let mut store = Store::open_without_full_repair(&root, Default::default()).unwrap();
        assert_eq!(store.info().unwrap(), info);
        assert_eq!(store.commit(&row(1)).unwrap().sequence, 1);
        assert_eq!(
            store
                .audit_page(store.pin(None).unwrap(), 0, PageLimits::default())
                .unwrap()
                .transactions as u64,
            info.head
        );
        len
    };
    let kept = close("kept", false);
    let trimmed = close("packed", true);
    assert!(trimmed + MIN_FREE <= kept, "{kept} -> {trimmed}");
}

#[test]
fn crash_after_packing_before_close_preserves_the_sealed_prefix() {
    if let Some(path) = std::env::var_os("QDB_TRIM_CRASH") {
        let mut store = Store::open(path, Default::default()).unwrap();
        assert!(store.trim_after_drain().unwrap());
        std::process::abort();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let mut store = sparse(&path, RecoveryMode::Scan);
    let batch = crate::partition::Batch::prepare_with(&store, 8, 0, true)
        .unwrap()
        .unwrap();
    batch.install(&mut store).unwrap();
    let info = store.info().unwrap();
    let pin = store.pin(None).unwrap();
    let before = store.feed(pin, 0, PageLimits::default()).unwrap().items;
    drop(store);
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "trim::tests::crash_after_packing_before_close_preserves_the_sealed_prefix",
        ])
        .env("QDB_TRIM_CRASH", &path)
        .output()
        .unwrap();
    assert_eq!(child.status.signal(), Some(6), "{child:?}");
    let mut store = Store::open(&path, Default::default()).unwrap();
    assert_eq!(store.info().unwrap(), info);
    assert!(store.compact_layout().unwrap());
    assert_eq!(store.commit(&row(7)).unwrap().sequence, 7);
    assert_eq!(
        store.feed(pin, 0, PageLimits::default()).unwrap().items,
        before
    );
    assert_eq!(store.commit(&row(17)).unwrap().sequence, 17);
}
