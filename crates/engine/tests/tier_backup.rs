//! Tier-aware offline backup: an attached tier directory never changes an
//! unrouted store's package, and unsafe tier-aware destinations are refused.

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qoredb::backup::{BackupOptions, backup, backup_bound, restore, verify};
use qoredb::service::{Client, MaintenanceOptions, PartitionOptions, Server, ServerOptions};
use qoredb::{CommitRequest, Error, Mutation, Operation, Selector, Store, StoreOptions};
use tempfile::tempdir;

const STORE: &str = "store.qdb";
const MANIFEST: &str = "manifest.json";

fn request(id: &str, entity: &str, payload: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.to_owned(),
        mutations: vec![Mutation {
            entity: entity.to_owned(),
            event_time: None,
            operation: Operation::Put {
                payload: payload.to_owned(),
            },
        }],
    }
}

fn entries(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A closed store root with one moderately sized commit.
fn sealed_source(temp: &Path) -> (PathBuf, u64) {
    let source = temp.join("source");
    let mut store = Store::create(&source, StoreOptions::default()).unwrap();
    store
        .commit(&request("one", "doc/a", &"a".repeat(4096)))
        .unwrap();
    drop(store);
    let length = fs::metadata(source.join(STORE)).unwrap().len();
    (source, length)
}

#[test]
fn an_unrouted_store_is_byte_identical_with_a_tier_directory() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let info = {
        let mut store = Store::create(&source, StoreOptions::default()).unwrap();
        store.commit(&request("a", "doc/a", "alpha")).unwrap();
        store.commit(&request("b", "doc/b", "beta")).unwrap();
        store.info().unwrap()
    };
    let before = fs::read(source.join(STORE)).unwrap();
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();

    let plain = temp.path().join("plain");
    let bound = temp.path().join("bound");
    let plain_report = backup(&source, &plain, BackupOptions::default()).unwrap();
    let bound_report =
        backup_bound(&source, &bound, BackupOptions::default(), Some(&tier)).unwrap();

    assert_eq!(bound_report, plain_report);
    assert_eq!(fs::read(bound.join(STORE)).unwrap(), before);
    assert_eq!(
        fs::read(bound.join(MANIFEST)).unwrap(),
        fs::read(plain.join(MANIFEST)).unwrap()
    );
    assert_eq!(entries(&bound), vec![MANIFEST.to_owned(), STORE.to_owned()]);
    assert_eq!(fs::read(source.join(STORE)).unwrap(), before);
    assert_eq!(fs::read_dir(&tier).unwrap().count(), 0, "tier was written");

    let verified = verify(&bound, BackupOptions::default()).unwrap();
    assert_eq!(verified.store, info);
    assert_eq!(verified.physical_bytes, bound_report.physical_bytes);

    let restored = temp.path().join("restored");
    let report = restore(&bound, &restored, BackupOptions::default()).unwrap();
    assert_eq!(report.store, info);
    let reopened = Store::open(&restored, StoreOptions::default()).unwrap();
    assert_eq!(reopened.info().unwrap(), info);
    assert_eq!(entries(&restored), vec![STORE.to_owned()]);
}

#[test]
fn sealed_ranges_are_identical_and_restored_with_a_tier_directory() {
    let temp = tempdir().unwrap();
    fs::set_permissions(temp.path(), Permissions::from_mode(0o700)).unwrap();
    let source = temp.path().join("source");
    let socket = temp.path().join("db.sock");
    let mut server = start_partitioned(&socket, &source);
    let mut client = server.client();
    for i in 0..16 {
        let entity = format!("doc/{}", i % 4);
        client
            .commit(&request(&format!("w{i}"), &entity, &format!("body {i}")))
            .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let status = client.partitions().unwrap();
        if !status.pending && status.info.through == 16 && status.info.partitions > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "sealed ranges did not settle: {:?} pending={}",
            status.info,
            status.pending
        );
        thread::sleep(Duration::from_millis(10));
    }
    drop(client);
    server.stop();

    let (info, partitions) = {
        let store = Store::open(&source, StoreOptions::default()).unwrap();
        (store.info().unwrap(), store.partitions().unwrap())
    };
    assert_eq!(partitions.through, 16);
    assert_eq!(partitions.hot_rows, 0);
    assert_eq!(partitions.packed_frame_bytes, info.stored_frame_bytes);
    let before = fs::read(source.join(STORE)).unwrap();

    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let plain = temp.path().join("plain");
    let bound = temp.path().join("bound");
    backup(&source, &plain, BackupOptions::default()).unwrap();
    let report = backup_bound(&source, &bound, BackupOptions::default(), Some(&tier)).unwrap();
    assert_eq!(report.store, info);
    assert_eq!(
        fs::read(bound.join(STORE)).unwrap(),
        fs::read(plain.join(STORE)).unwrap()
    );
    assert_eq!(fs::read(bound.join(STORE)).unwrap(), before);
    assert_eq!(fs::read(source.join(STORE)).unwrap(), before);
    assert_eq!(fs::read_dir(&tier).unwrap().count(), 0, "tier was written");

    verify(&bound, BackupOptions::default()).unwrap();
    let restored = temp.path().join("restored");
    let report = restore(&bound, &restored, BackupOptions::default()).unwrap();
    assert_eq!(report.store, info);
    let reopened = Store::open(&restored, StoreOptions::default()).unwrap();
    assert_eq!(reopened.info().unwrap(), info);
    assert_eq!(reopened.partitions().unwrap(), partitions);
    let cut = reopened.pin(None).unwrap();
    let version = reopened
        .point(cut, "doc/0", Selector::Latest)
        .unwrap()
        .expect("sealed version");
    assert_eq!(version.operation.payload(), Some("body 12"));
}

#[test]
fn a_missing_tier_directory_is_refused() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    let destination = temp.path().join("package");
    let missing = temp.path().join("missing");
    let error = backup_bound(
        &source,
        &destination,
        BackupOptions::default(),
        Some(&missing),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn a_symlinked_tier_directory_is_refused() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    let real = temp.path().join("real");
    fs::create_dir(&real).unwrap();
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let destination = temp.path().join("package");
    let error =
        backup_bound(&source, &destination, BackupOptions::default(), Some(&link)).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn a_destination_inside_the_tier_directory_is_refused() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let destination = tier.join("package");
    let error =
        backup_bound(&source, &destination, BackupOptions::default(), Some(&tier)).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
    assert_eq!(fs::read_dir(&tier).unwrap().count(), 0);
}

#[test]
fn a_tier_directory_that_is_the_store_root_is_refused() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    let destination = temp.path().join("package");
    let error = backup_bound(
        &source,
        &destination,
        BackupOptions::default(),
        Some(&source),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn a_tier_directory_nested_in_the_store_root_is_refused() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    let tier = source.join("tier");
    fs::create_dir(&tier).unwrap();
    let destination = temp.path().join("package");
    let error =
        backup_bound(&source, &destination, BackupOptions::default(), Some(&tier)).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn tier_aware_backup_still_enforces_the_source_catalog_cap() {
    let temp = tempdir().unwrap();
    let (source, length) = sealed_source(temp.path());
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let destination = temp.path().join("package");
    let options = BackupOptions {
        max_bytes: length - 1,
    };
    let error = backup_bound(&source, &destination, options, Some(&tier)).unwrap_err();
    assert!(matches!(error, Error::Limit(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn tier_aware_backup_refuses_extra_source_entries() {
    let temp = tempdir().unwrap();
    let (source, _) = sealed_source(temp.path());
    fs::write(source.join("stray"), b"x").unwrap();
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let destination = temp.path().join("package");
    let error =
        backup_bound(&source, &destination, BackupOptions::default(), Some(&tier)).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!destination.exists());
}

struct Running {
    socket: PathBuf,
    thread: Option<JoinHandle<io::Result<()>>>,
}

fn start_partitioned(socket: &Path, root: &Path) -> Running {
    let store = Store::create(root, StoreOptions::default()).unwrap();
    let server = Server::bind_partitioned(
        store,
        socket,
        ServerOptions::default(),
        1,
        MaintenanceOptions::default(),
        PartitionOptions {
            rows: 4,
            hot_rows: 0,
            interval_ms: 1,
        },
    )
    .unwrap();
    let socket = socket.to_path_buf();
    let thread = thread::spawn(move || server.run());
    Running {
        socket,
        thread: Some(thread),
    }
}

impl Running {
    fn client(&self) -> Client {
        Client::connect_with_timeout(&self.socket, Duration::from_secs(10)).unwrap()
    }

    fn stop(&mut self) {
        let Some(handle) = self.thread.take() else {
            return;
        };
        let closed = Client::connect_with_timeout(&self.socket, Duration::from_secs(3))
            .and_then(|mut client| client.shutdown());
        if closed.is_ok() {
            handle
                .join()
                .expect("server thread panicked")
                .expect("server run failed");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}
