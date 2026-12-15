use super::*;
use crate::{CommitRequest, Mutation, Operation, PageLimits, RecoveryMode, Selector};
use std::{cell::Cell, fs, os::unix::process::ExitStatusExt, process::Command};
mod adaptive;
mod code;
mod mirror;
mod pool;
mod proofs;

thread_local! {
    static ABORT: Cell<u8> = const {Cell::new(0)};
}

pub(super) fn crash(point: u8) {
    if ABORT.get() == point {
        std::process::abort();
    }
}

fn row(i: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("receipt-{i}"),
        mutations: vec![Mutation {
            entity: "key".into(),
            event_time: Some(i as i64),
            operation: Operation::Put {
                payload: format!("original {i}"),
            },
        }],
    }
}

fn seed(mode: RecoveryMode) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let tier = dir.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let mut db = Store::create_with_recovery(&path, StoreOptions::default(), mode).unwrap();
    for i in 1..=5 {
        db.commit(&row(i)).unwrap();
    }
    for _ in 0..2 {
        Batch::prepare(&db, 2, 1)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    drop(db);
    let db = Store::open_bound(path, StoreOptions::default(), Some(&tier)).unwrap();
    (dir, db)
}

fn transfer(db: &Store) -> Transfer {
    Transfer::prepare(db).unwrap().unwrap()
}

#[test]
fn process_loss_before_and_after_route_switch_reuses_durable_files() {
    if let Some(name) = std::env::var_os("QOREDB_TIER_CRASH") {
        let root = Path::new(&name);
        let mut db = Store::open_bound(
            root.join("db"),
            StoreOptions::default(),
            Some(&root.join("tier")),
        )
        .unwrap();
        ABORT.set(std::env::var("QOREDB_TIER_POINT").unwrap().parse().unwrap());
        transfer(&db).install(&mut db).unwrap();
        panic!("missed tier crash point");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for point in [1, 2, 3] {
            let (dir, db) = seed(mode);
            let expected = db.info().unwrap();
            drop(db);
            let output=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","partition::external::tests::process_loss_before_and_after_route_switch_reuses_durable_files"])
                .env("QOREDB_TIER_CRASH",dir.path()).env("QOREDB_TIER_POINT",point.to_string()).output().unwrap();
            assert_eq!(output.status.signal(), Some(6), "{output:?}");
            let tier = dir.path().join("tier");
            assert_eq!(fs::read_dir(&tier).unwrap().count(), 1);
            let mut db =
                Store::open_bound(dir.path().join("db"), StoreOptions::default(), Some(&tier))
                    .unwrap();
            let info = db.tier().unwrap();
            assert_eq!(info.through, if point == 3 { 2 } else { 0 });
            let next = transfer(&db);
            assert_eq!(next.created(), point == 3);
            next.install(&mut db).unwrap();
            if point != 3 {
                transfer(&db).install(&mut db).unwrap();
            }
            assert!(Transfer::prepare(&db).unwrap().is_none());
            assert_eq!(db.tier().unwrap().through, 4);
            assert_eq!(db.info().unwrap(), expected);
            assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
                    .unwrap()
                    .transactions,
                5
            );
            assert_eq!(fs::read_dir(&tier).unwrap().count(), 2);
        }
    }
}

#[test]
fn existing_snapshots_use_their_own_route_and_a_later_seal_preserves_it() {
    let (_dir, mut db) = seed(RecoveryMode::Scan);
    let snapshot = db.db.begin_read().unwrap();
    let old = Frames::open(&snapshot, None).unwrap();
    let local = old.get(1).unwrap().value().to_vec();
    let first = transfer(&db);
    let duplicate = transfer(&db);
    assert!(first.created() && !duplicate.created());
    db.commit(&row(6)).unwrap();
    let prepared = Batch::prepare(&db, 2, 0).unwrap().unwrap();
    first.install(&mut db).unwrap();
    prepared.install(&mut db).unwrap();
    assert!(matches!(duplicate.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.tier().unwrap().through, 2);
    let current = db.db.begin_read().unwrap();
    assert_eq!(
        current
            .open_table(PACKS)
            .unwrap()
            .get(2)
            .unwrap()
            .unwrap()
            .value()
            .len(),
        crate::tier::LOCATOR_BYTES
    );
    assert!(Frames::open(&current, None).is_err());
    assert_eq!(old.get(1).unwrap().value(), local);
    assert_eq!(
        Frames::open(&current, db.tier.as_ref())
            .unwrap()
            .get(1)
            .unwrap()
            .value(),
        local
    );
    assert_eq!(db.pin(None).unwrap().sequence, 6);
    let mut auditor = db.audit_reader().unwrap();
    while let Some(t) = Transfer::prepare(&db).unwrap() {
        t.install(&mut db).unwrap();
    }
    assert_eq!(
        auditor
            .audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .transactions,
        6
    );
}

#[test]
fn missing_replaced_or_linked_object_never_falls_back() {
    for kind in ["missing", "changed", "symlink", "hardlink", "short"] {
        let (dir, mut db) = seed(RecoveryMode::Scan);
        transfer(&db).install(&mut db).unwrap();
        let root = dir.path().join("tier");
        let path = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        let saved = dir.path().join("original");
        fs::copy(&path, &saved).unwrap();
        match kind {
            "changed" => {
                let mut bytes = fs::read(&path).unwrap();
                bytes[12] ^= 1;
                fs::write(&path, bytes).unwrap();
            }
            "short" => fs::write(&path, b"short").unwrap(),
            "hardlink" => fs::hard_link(&path, dir.path().join("alias")).unwrap(),
            _ => {
                fs::remove_file(&path).unwrap();
                if kind == "symlink" {
                    std::os::unix::fs::symlink(&saved, &path).unwrap();
                }
            }
        }
        let cut = db.pin(None).unwrap();
        assert!(db.point(cut, "key", Selector::Oldest).is_err());
        assert!(matches!(db.commit(&row(6)), Err(Error::NeedsRecovery)));
        drop(db);
        let path = dir.path().join("db");
        assert!(Store::open(&path, StoreOptions::default()).is_err());
        assert!(Store::open_bound(&path, StoreOptions::default(), Some(&root)).is_err());
    }
}

#[test]
fn unreferenced_collision_cannot_replace_published_local_data() {
    let (dir, db) = seed(RecoveryMode::Scan);
    let t = transfer(&db);
    drop(t);
    let root = dir.path().join("tier");
    let path = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
    fs::write(&path, "different").unwrap();
    assert!(Transfer::prepare(&db).is_err());
    assert_eq!(fs::read(path).unwrap(), b"different");
    drop(db);
    let db = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(db.tier().unwrap().through, 0);
    assert_eq!(
        db.feed(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .items
            .len(),
        5
    );
}

#[test]
fn vanished_preparation_never_loses_the_last_copy() {
    let (dir, mut db) = seed(RecoveryMode::Scan);
    let prepared = transfer(&db);
    let root = dir.path().join("tier");
    let path = fs::read_dir(root).unwrap().next().unwrap().unwrap().path();
    fs::remove_file(path).unwrap();
    assert!(matches!(prepared.install(&mut db), Err(Error::Corrupt(_))));
    drop(db);
    let db = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
    assert_eq!(db.tier().unwrap().through, 0);
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .transactions,
        5
    );
}

#[test]
fn replaced_directory_refuses_switch_and_does_not_follow_symlinks() {
    let (dir, mut db) = seed(RecoveryMode::Scan);
    let prepared = transfer(&db);
    let root = dir.path().join("tier");
    let moved = dir.path().join("other");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(prepared.install(&mut db).is_err());
    drop(db);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    let alias = dir.path().join("alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let path = dir.path().join("db");
    for bad in [&alias, &path, dir.path()] {
        assert!(Store::open_bound(&path, StoreOptions::default(), Some(bad)).is_err());
    }
    assert_eq!(
        Store::open(path, StoreOptions::default())
            .unwrap()
            .tier()
            .unwrap()
            .through,
        0
    );
}
