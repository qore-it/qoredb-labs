//! No-movement controls, restart persistence and changed policies.

use crate::support::*;

#[test]
fn legacy_binds_and_defaults_never_move_frames() {
    let options = PartitionOptions::default();
    assert_eq!(
        (options.rows, options.hot_rows, options.interval_ms),
        (64, 128, 25)
    );
    for invalid in [
        PartitionOptions { rows: 0, ..options },
        PartitionOptions {
            rows: 257,
            ..options
        },
        PartitionOptions {
            hot_rows: 1_000_001,
            ..options
        },
        PartitionOptions {
            interval_ms: 0,
            ..options
        },
        PartitionOptions {
            interval_ms: 60_001,
            ..options
        },
    ] {
        assert_eq!(
            invalid.validate().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    seed(&root, 12);
    let store = Store::open(&root, StoreOptions::default()).unwrap();
    let before = store.partitions().unwrap();
    assert_eq!(before.store_id, store.info().unwrap().store_id);
    assert_eq!((before.head, before.through), (12, 0));
    assert_eq!((before.partitions, before.hot_rows), (0, 12));
    assert_eq!((before.packed_frame_bytes, before.directory_bytes), (0, 0));
    assert_eq!(before.hot_rows, before.head - before.through);
    drop(store);

    for kind in [
        Legacy::Bind,
        Legacy::Grouped,
        Legacy::Managed(MaintenanceOptions::default()),
    ] {
        let mut server = Running::legacy(&socket, &root, kind);
        let mut client = server.client();
        let status = client.partitions().unwrap();
        assert_eq!(status.options, None);
        assert!(!status.pending);
        assert_eq!(status.info, before);
        assert_eq!(
            (
                status.batches,
                status.moved_transactions,
                status.moved_bytes,
                status.decoded_bytes,
                status.max_batch_transactions,
                status.max_batch_bytes,
                status.prepare_us,
                status.writer_us,
                status.max_writer_us,
            ),
            (0, 0, 0, 0, 0, 0, 0, 0, 0)
        );
        server.stop();
    }

    let mut server = Running::legacy(&socket, &root, Legacy::Bind);
    let mut client = server.client();
    for i in 12..16 {
        commit(&mut client, i);
    }
    let status = client.partitions().unwrap();
    assert_eq!(status.options, None);
    assert!(!status.pending);
    assert_eq!((status.info.head, status.info.through), (16, 0));
    assert_eq!((status.info.partitions, status.info.hot_rows), (0, 16));
    assert_eq!(status.batches, 0);
    assert_eq!(status.moved_transactions, 0);
    assert_eq!(status.moved_bytes, 0);
    let head = client.pin("main", None).unwrap();
    assert_latest(&mut client, &head, 16);
    server.stop();
}

#[test]
fn restart_preserves_movement_and_applies_a_changed_policy() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let first = PartitionOptions {
        rows: 4,
        hot_rows: 0,
        interval_ms: 1,
    };
    let mut server =
        Running::created_partitioned(&socket, &root, 4, MaintenanceOptions::default(), first);
    let mut client = server.client();
    for i in 0..12 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 12, WAIT);
    assert_eq!(settled.batches, 3);
    assert_eq!(settled.info.partitions, 3);
    assert_eq!(settled.info.hot_rows, 0);
    let recorded = settled.info;
    server.stop();

    let store = Store::open(&root, StoreOptions::default()).unwrap();
    let persisted = store.partitions().unwrap();
    assert_eq!(persisted, recorded);
    assert_eq!((persisted.head, persisted.through), (12, 12));
    drop(store);

    let changed = PartitionOptions {
        rows: 1,
        hot_rows: 0,
        interval_ms: 1,
    };
    let mut server =
        Running::partitioned(&socket, &root, 2, MaintenanceOptions::default(), changed);
    let mut client = server.client();
    let restarted = client.partitions().unwrap();
    assert_eq!(restarted.options, Some(changed));
    assert!(!restarted.pending);
    assert_eq!(restarted.info, recorded);
    assert_eq!(
        (
            restarted.batches,
            restarted.moved_transactions,
            restarted.moved_bytes,
            restarted.decoded_bytes,
            restarted.max_batch_transactions,
            restarted.prepare_us,
            restarted.writer_us,
            restarted.max_writer_us,
        ),
        (0, 0, 0, 0, 0, 0, 0, 0)
    );
    let old = client.pin("main", Some(12)).unwrap();
    assert_latest(&mut client, &old, 12);
    let exact = point(
        &mut client,
        &old,
        &entity(0),
        Selector::Exact(VersionId {
            transaction: 1,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(exact.version.operation.payload(), Some(payload(0).as_str()));

    for i in 12..15 {
        commit(&mut client, i);
    }
    let moved = wait_settled(&mut client, 15, WAIT);
    assert_eq!(moved.options, Some(changed));
    assert_eq!((moved.info.head, moved.info.through), (15, 15));
    assert_eq!(moved.info.hot_rows, 0);
    assert_eq!(moved.info.partitions, recorded.partitions + 3);
    assert_eq!(moved.batches, 3);
    assert_eq!(moved.moved_transactions, 3);
    assert_eq!(moved.max_batch_transactions, 1);
    assert!(moved.moved_bytes > 0);
    assert!(moved.moved_bytes <= moved.info.packed_frame_bytes);
    let head = client.pin("main", None).unwrap();
    assert_eq!(head.sequence, 15);
    assert_latest(&mut client, &head, 15);
    let new_exact = point(
        &mut client,
        &head,
        &entity(2),
        Selector::Exact(VersionId {
            transaction: 13,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(
        new_exact.version.operation.payload(),
        Some(payload(12).as_str())
    );
    let current = moved.info;
    server.stop();

    let store = Store::open(&root, StoreOptions::default()).unwrap();
    assert_eq!(store.partitions().unwrap(), current);
}

#[test]
fn a_legacy_restart_preserves_sealed_ranges_and_moves_nothing() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let mut server = Running::created_partitioned(
        &socket,
        &root,
        2,
        MaintenanceOptions::default(),
        PartitionOptions {
            rows: 3,
            hot_rows: 0,
            interval_ms: 1,
        },
    );
    let mut client = server.client();
    for i in 0..9 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 9, WAIT);
    assert_eq!((settled.batches, settled.info.partitions), (3, 3));
    let recorded = settled.info;
    server.stop();

    let mut server = Running::legacy(&socket, &root, Legacy::Grouped);
    let mut client = server.client();
    let restarted = client.partitions().unwrap();
    assert_eq!(restarted.options, None);
    assert!(!restarted.pending);
    assert_eq!(restarted.info, recorded);
    assert_eq!(restarted.batches, 0);
    assert_eq!(restarted.moved_transactions, 0);
    for i in 9..15 {
        commit(&mut client, i);
    }
    let status = client.partitions().unwrap();
    assert_eq!(status.options, None);
    assert!(!status.pending);
    assert_eq!((status.info.head, status.info.through), (15, 9));
    assert_eq!((status.info.partitions, status.info.hot_rows), (3, 6));
    assert_eq!(status.batches, 0);
    assert_eq!(status.moved_transactions, 0);
    assert_eq!(status.moved_bytes, 0);
    let sealed = client.pin("main", Some(9)).unwrap();
    assert_latest(&mut client, &sealed, 9);
    let head = client.pin("main", None).unwrap();
    assert_eq!(head.sequence, 15);
    assert_latest(&mut client, &head, 15);
    let moved = point(
        &mut client,
        &head,
        &entity(0),
        Selector::Exact(VersionId {
            transaction: 1,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(moved.version.operation.payload(), Some(payload(0).as_str()));
    server.stop();

    let store = Store::open(&root, StoreOptions::default()).unwrap();
    let final_info = store.partitions().unwrap();
    assert_eq!((final_info.head, final_info.through), (15, 9));
    assert_eq!(final_info.partitions, recorded.partitions);
    assert_eq!(final_info.packed_frame_bytes, recorded.packed_frame_bytes);
    assert_eq!(final_info.directory_bytes, recorded.directory_bytes);
}
