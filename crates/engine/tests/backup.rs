use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use qoredb::backup::{BackupOptions, backup, restore, verify};
use qoredb::{
    CommitRequest, Error, Mutation, Operation, Receipt, Selector, Store, StoreInfo, StoreOptions,
};
use tempfile::tempdir;

const STORE: &str = "store.qdb";
const MANIFEST: &str = "manifest.json";

fn request(id: &str, entity: &str, payload: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.to_owned(),
        mutations: vec![Mutation {
            entity: entity.to_owned(),
            event_time: Some(7),
            operation: Operation::Put {
                payload: payload.to_owned(),
            },
        }],
    }
}

fn new_store(root: &Path) -> Store {
    Store::create(root, StoreOptions::default()).expect("create store")
}

fn populate(root: &Path) -> (StoreInfo, Receipt, CommitRequest) {
    let mut store = new_store(root);
    let first = request("retry-1", "doc/a", "alpha");
    let receipt = store.commit(&first).expect("first commit");
    store
        .commit(&request("retry-2", "doc/b", "beta"))
        .expect("second commit");
    let info = store.info().expect("info");
    drop(store);
    (info, receipt, first)
}

fn verified_package(temp: &Path) -> (StoreInfo, Receipt, CommitRequest, std::path::PathBuf) {
    let source = temp.join("source");
    let (info, receipt, req) = populate(&source);
    let package = temp.join("package");
    backup(&source, &package, BackupOptions::default()).expect("backup");
    (info, receipt, req, package)
}

fn entries(path: &Path) -> Vec<OsString> {
    let mut names: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

#[test]
fn backup_verify_restore_preserves_history_and_retry_ids() {
    let temp = tempdir().unwrap();
    let (info, receipt, first, package) = verified_package(temp.path());
    let backup_report = verify(&package, BackupOptions::default()).expect("verify");
    assert_eq!(backup_report.store, info);
    assert_eq!(backup_report.sha256.len(), 64);
    assert_eq!(
        backup_report.physical_bytes,
        fs::metadata(package.join(STORE)).unwrap().len()
    );

    let restored_root = temp.path().join("restored");
    let restored = restore(&package, &restored_root, BackupOptions::default()).expect("restore");
    assert_eq!(restored.store, info);
    assert_eq!(restored.physical_bytes, backup_report.physical_bytes);
    assert_eq!(entries(&restored_root), vec![OsString::from(STORE)]);

    let mut reopened = Store::open(&restored_root, StoreOptions::default()).expect("open restored");
    assert_eq!(reopened.info().unwrap(), info);
    let cut = reopened.pin(None).unwrap();
    let version = reopened
        .point(cut, "doc/a", Selector::Latest)
        .unwrap()
        .expect("version");
    assert_eq!(
        version.operation,
        Operation::Put {
            payload: "alpha".to_owned()
        }
    );
    let retried = reopened.commit(&first).unwrap();
    assert_eq!(retried, receipt);
    let after = reopened.info().unwrap();
    assert_eq!(after.head, info.head);
    assert_eq!(after.events, info.events);
}

#[test]
fn backup_package_has_payload_then_manifest_and_reports_physical_bytes() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let info = {
        let mut store = new_store(&source);
        store.commit(&request("one", "doc/a", "payload")).unwrap();
        store.info().unwrap()
    };
    let package = temp.path().join("package");
    let report = backup(&source, &package, BackupOptions::default()).unwrap();
    assert_eq!(report.store, info);
    assert_eq!(
        report.physical_bytes,
        fs::metadata(source.join(STORE)).unwrap().len()
    );
    assert_eq!(
        entries(&package),
        vec![OsString::from(MANIFEST), OsString::from(STORE)]
    );
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("\"physical_bytes\""));
    assert!(json.contains(&report.sha256));
}

#[test]
fn backup_refuses_a_live_writable_store() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let mut store = new_store(&source);
    store.commit(&request("live", "doc/a", "payload")).unwrap();
    let package = temp.path().join("package");
    let error = backup(&source, &package, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!package.exists());
    drop(store);
}

#[test]
fn backup_refuses_a_non_directory_or_missing_source() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("plain");
    fs::write(&file, b"not a store").unwrap();
    let error = backup(&file, &temp.path().join("a"), BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    let error = backup(
        &temp.path().join("missing"),
        &temp.path().join("b"),
        BackupOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
}

#[test]
fn backup_refuses_symlinked_root_and_payload() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    new_store(&source);
    let link = temp.path().join("linked-source");
    std::os::unix::fs::symlink(&source, &link).unwrap();
    let error = backup(&link, &temp.path().join("a"), BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");

    let wrapper = temp.path().join("wrapper");
    fs::create_dir(&wrapper).unwrap();
    std::os::unix::fs::symlink(source.join(STORE), wrapper.join(STORE)).unwrap();
    let error = backup(&wrapper, &temp.path().join("b"), BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
}

#[test]
fn backup_refuses_extra_root_entries_and_existing_destination() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    new_store(&source);
    fs::write(source.join("extra"), b"ambiguous").unwrap();
    let error = backup(&source, &temp.path().join("a"), BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");

    let source = temp.path().join("source2");
    new_store(&source);
    let destination = temp.path().join("existing");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("marker"), b"keep").unwrap();
    let error = backup(&source, &destination, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert_eq!(fs::read(destination.join("marker")).unwrap(), b"keep");
}

#[test]
fn backup_refuses_a_destination_inside_the_store() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    new_store(&source);
    let nested = source.join("nested");
    let error = backup(&source, &nested, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!nested.exists());
}

#[test]
fn restore_refuses_a_destination_inside_the_package() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let nested = package.join("nested");
    let error = restore(&package, &nested, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert!(!nested.exists());
    assert!(verify(&package, BackupOptions::default()).is_ok());
}

#[test]
fn backup_enforces_the_physical_byte_cap_without_leaving_a_package() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    new_store(&source);
    let length = fs::metadata(source.join(STORE)).unwrap().len();
    let package = temp.path().join("package");
    let error = backup(
        &source,
        &package,
        BackupOptions {
            max_bytes: length - 1,
        },
    )
    .unwrap_err();
    assert!(matches!(error, Error::Limit(_)), "{error}");
    assert!(!package.exists());
}

#[test]
fn backup_does_not_modify_the_source_bytes() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let info = {
        let mut store = new_store(&source);
        store.commit(&request("one", "doc/a", "payload")).unwrap();
        store.info().unwrap()
    };
    let before = fs::read(source.join(STORE)).unwrap();
    let report = backup(
        &source,
        &temp.path().join("package"),
        BackupOptions::default(),
    )
    .unwrap();
    assert_eq!(fs::read(source.join(STORE)).unwrap(), before);
    assert_eq!(report.store, info);
}

#[test]
fn verify_detects_a_changed_byte_and_restore_does_not_publish() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let payload = package.join(STORE);
    let length = fs::metadata(&payload).unwrap().len();
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&payload)
        .unwrap();
    file.seek(SeekFrom::Start(length - 1)).unwrap();
    let mut byte = [0u8; 1];
    file.read_exact(&mut byte).unwrap();
    byte[0] ^= 0xff;
    file.seek(SeekFrom::Start(length - 1)).unwrap();
    file.write_all(&byte).unwrap();
    file.sync_all().unwrap();
    drop(file);

    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(
        matches!(error, Error::Corrupt(_) | Error::Storage(_)),
        "{error}"
    );
    let destination = temp.path().join("restored");
    assert!(restore(&package, &destination, BackupOptions::default()).is_err());
    assert!(!destination.exists());
}

#[test]
fn verify_detects_truncation_and_manifest_tampering() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let payload = package.join(STORE);
    let length = fs::metadata(&payload).unwrap().len();
    OpenOptions::new()
        .write(true)
        .open(&payload)
        .unwrap()
        .set_len(length - 1)
        .unwrap();
    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(
        matches!(error, Error::Corrupt(_) | Error::Storage(_)),
        "{error}"
    );

    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    let (_, _, _, package) = verified_package(&other);
    let manifest = package.join(MANIFEST);
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let head = value["store"]["head"].as_u64().unwrap();
    value["store"]["head"] = serde_json::json!(head + 1);
    fs::write(&manifest, serde_json::to_vec(&value).unwrap()).unwrap();
    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Corrupt(_)), "{error}");
}

#[test]
fn verify_rejects_a_symlinked_payload_and_a_missing_manifest() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    fs::remove_file(package.join(STORE)).unwrap();
    std::os::unix::fs::symlink(temp.path().join("source").join(STORE), package.join(STORE))
        .unwrap();
    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");

    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    let (_, _, _, package) = verified_package(&other);
    fs::remove_file(package.join(MANIFEST)).unwrap();
    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
}

#[test]
fn verify_refuses_a_writable_package_and_enforces_the_cap() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let writable = redb::Database::open(package.join(STORE)).unwrap();
    let error = verify(&package, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    drop(writable);

    let error = verify(&package, BackupOptions { max_bytes: 1 }).unwrap_err();
    assert!(matches!(error, Error::Limit(_)), "{error}");
}

#[test]
fn restore_refuses_to_overwrite_an_existing_destination() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let destination = temp.path().join("restored");
    fs::create_dir(&destination).unwrap();
    let error = restore(&package, &destination, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);

    fs::write(destination.join("marker"), b"keep").unwrap();
    let error = restore(&package, &destination, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
    assert_eq!(fs::read(destination.join("marker")).unwrap(), b"keep");
    assert_eq!(entries(&destination), vec![OsString::from("marker")]);
}

#[test]
fn restore_leaves_no_staging_directory_when_checksum_fails() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let manifest = package.join(MANIFEST);
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    value["file"]["sha256"] = serde_json::json!("00".repeat(32));
    fs::write(&manifest, serde_json::to_vec(&value).unwrap()).unwrap();

    let destination = temp.path().join("restored");
    let error = restore(&package, &destination, BackupOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Corrupt(_)), "{error}");
    assert!(!destination.exists());
    for entry in fs::read_dir(temp.path()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains("qoredb-restore"), "leftover staging: {name}");
    }
}

#[test]
fn restore_enforces_the_cap_before_creating_anything() {
    let temp = tempdir().unwrap();
    let (_, _, _, package) = verified_package(temp.path());
    let destination = temp.path().join("restored");
    let error = restore(&package, &destination, BackupOptions { max_bytes: 1 }).unwrap_err();
    assert!(matches!(error, Error::Limit(_)), "{error}");
    assert!(!destination.exists());
}

#[test]
fn empty_or_zero_cap_options_are_rejected() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    new_store(&source);
    for action in [
        backup(
            &source,
            &temp.path().join("a"),
            BackupOptions { max_bytes: 0 },
        )
        .map(|_| ()),
        verify(&temp.path().join("b"), BackupOptions { max_bytes: 0 }).map(|_| ()),
        restore(
            &temp.path().join("c"),
            &temp.path().join("d"),
            BackupOptions { max_bytes: 0 },
        )
        .map(|_| ()),
    ] {
        let error = action.unwrap_err();
        assert!(matches!(error, Error::Invalid(_)), "{error}");
    }
}
