//! Portable coded backup and restore once the code directories disappear.
use super::{healthy, move_members, ready, sample, serve};
use crate::support::*;
use qoredb::TierReadMode;
use qoredb::backup::{BackupOptions, backup_code, restore};

#[test]
fn coded_backup_rehydrates_the_history_once_the_code_directories_are_gone() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code, socket) = (root.join("db"), root.join("code"), root.join("db.sock"));
    let mut server = serve(root, false, TierReadMode::Frame, false).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    healthy(&mut c, 32);
    let head = c.pin("main", None).unwrap();
    let feed = c.feed(&head, 0, PageLimits::default()).unwrap();
    let retried = c.commit(&request("w3", mutation(3))).unwrap();
    server.stop();

    let options = BackupOptions::default();
    assert!(backup_code(&db, &code.join("inside"), options, &code).is_err());
    // Two pairs offline still package a portable history from the survivors.
    move_members(root, 0b0000_1111, true);
    let package = root.join("portable");
    backup_code(&db, &package, options, &code).unwrap();
    // A third affected pair cannot be opened at all.
    move_members(root, 0b0001_0000, true);
    assert!(Store::open_without_full_repair_code(&db, StoreOptions::default(), &code).is_err());
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    assert!(!socket.exists());

    let restored = root.join("detached");
    restore(&package, &restored, options).unwrap();
    let mut copy = Running::legacy(&root.join("copy.sock"), &restored, Legacy::Bind);
    let mut reader = copy.client();
    let state = reader.tier_code().unwrap();
    assert!(!state.enabled);
    assert_eq!(
        (state.external_through, state.shards, state.available_mask),
        (0, 0, 0)
    );
    assert_eq!(
        reader.feed(&head, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    assert_eq!(
        reader
            .audit(&head, 0, PageLimits::default())
            .unwrap()
            .transactions,
        32
    );
    assert_latest(&mut reader, &head, 32);
    assert_eq!(reader.commit(&request("w3", mutation(3))).unwrap(), retried);
    copy.stop();
}
