//! Degraded serving, hot writes, a refused third loss, rebind and backup.
use super::support::*;
use qoredb::VersionId;
use qoredb::backup::{BackupOptions, backup_code, restore};

const WIDTH: usize = 4;

#[test]
fn two_missing_groups_refuse_writes_and_serve_the_extent_history() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let answers = reference(root);
    assert_eq!(seal_backlog(root, 32), 8);
    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let state = wait_ranges(&mut c, 8);
    assert_eq!(state.extents, 2);
    let files = read_extents(root);
    let cut = c.pin("main", None).unwrap();
    c.fork("private", &cut).unwrap();
    let inherited = c.pin("private", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let delivery = c.poll("consumer", PageLimits::default(), 0).unwrap();
    let retried = c.commit(&request("w2", mutation(2))).unwrap();
    server.stop();

    let mut written = 32;
    for first in 0..4u8 {
        for second in first + 1..4u8 {
            let unavailable = (3 << (2 * first)) | (3 << (2 * second));
            move_members(root, unavailable, true);
            assert!(
                bind(root, Plan::extents(WIDTH)).is_err(),
                "a writable bind accepted two missing groups"
            );
            assert!(!root.join("db.sock").exists());

            let mut degraded = bind(root, Plan::extents(WIDTH).serve()).unwrap();
            let mut c = degraded.client();
            let code = c.tier_code().unwrap();
            assert_eq!(code.available_mask, !unavailable);
            assert_eq!((code.shards, code.external_through), (4, 32));
            let state = c.code_extents().unwrap();
            assert_eq!((state.extents, state.width), (2, WIDTH as u64));
            // Two surviving groups reconstruct every range at its offset.
            assert_answers(&mut c, &cut, &answers);
            assert_latest(&mut c, &inherited, 32);
            assert_eq!(
                c.poll("consumer", PageLimits::default(), 0).unwrap(),
                delivery
            );
            assert_eq!(c.commit(&request("w2", mutation(2))).unwrap(), retried);
            // Hot writes publish while placement and transfer stay paused.
            assert_eq!(commit(&mut c, written).sequence, written as u64 + 1);
            written += 1;
            let grown = c.code_extents().unwrap();
            assert_eq!(grown.external_through, 32, "an unsealed position moved");
            let last = written - 1;
            let head = c.pin("main", None).unwrap();
            let found = point(
                &mut c,
                &head,
                &entity(last),
                Selector::Exact(VersionId {
                    transaction: last as u64 + 1,
                    ordinal: 0,
                }),
            )
            .unwrap();
            assert_eq!(
                found.version.operation.payload(),
                Some(payload(last).as_str())
            );
            degraded.stop();
            move_members(root, unavailable, false);
        }
    }

    // A third affected group refuses every writable open, and no socket is left.
    let third = 0b0000_1111 | 0b0001_0000;
    move_members(root, third, true);
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    assert!(Store::open_without_full_repair_code(&db, StoreOptions::default(), &code).is_err());
    assert!(!root.join("db.sock").exists());
    move_members(root, third, false);

    // A healthy rebind keeps every extent file and serves the grown prefix.
    let mut resumed = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = resumed.client();
    let kept = read_extents(root);
    for (key, bytes) in &files {
        assert_eq!(kept.get(key), Some(bytes), "the rebind changed an extent");
    }
    let state = c.code_extents().unwrap();
    assert!(
        state.extents >= 2,
        "the resumed bind lost the installed extents"
    );
    assert!(state.external_ranges >= 8, "the sealed prefix is intact");
    assert_answers(&mut c, &cut, &answers);
    let head = c.pin("main", None).unwrap();
    let last = written - 1;
    let found = point(
        &mut c,
        &head,
        &entity(last),
        Selector::Exact(VersionId {
            transaction: last as u64 + 1,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(
        found.version.operation.payload(),
        Some(payload(last).as_str())
    );
    resumed.stop();
}

#[test]
fn a_portable_backup_rehydrates_an_extent_history_with_two_groups_offline() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let answers = reference(root);
    assert_eq!(seal_backlog(root, 32), 8);
    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let state = wait_ranges(&mut c, 8);
    assert_eq!(state.extents, 2);
    let head = c.pin("main", None).unwrap();
    let retried = c.commit(&request("w3", mutation(3))).unwrap();
    server.stop();

    let options = BackupOptions::default();
    assert!(
        backup_code(&db, &code.join("inside"), options, &code).is_err(),
        "a package inside the coded tier was admitted"
    );
    // Two missing groups still package a portable history from the survivors.
    move_members(root, 0b0000_1111, true);
    let package = root.join("portable");
    backup_code(&db, &package, options, &code).unwrap();
    // A third affected pair cannot be opened at all.
    move_members(root, 0b0001_0000, true);
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    assert!(!root.join("db.sock").exists());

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
    assert_answers(&mut reader, &head, &answers);
    assert_latest(&mut reader, &head, 32);
    assert_eq!(reader.commit(&request("w3", mutation(3))).unwrap(), retried);
    copy.stop();
    move_members(root, 0b0001_1111, false);
}
