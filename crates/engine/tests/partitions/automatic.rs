//! Automatic thresholds, batch accounting and worker wake-up.

use crate::support::*;
use std::sync::Barrier;

#[test]
fn a_new_store_seals_whole_batches_and_reports_cumulative_work() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let partition = PartitionOptions {
        rows: 4,
        hot_rows: 0,
        interval_ms: 1,
    };
    let mut server =
        Running::created_partitioned(&socket, &root, 4, MaintenanceOptions::default(), partition);
    let mut client = server.client();
    let zero = client.partitions().unwrap();
    assert_eq!(zero.options, Some(partition));
    assert!(!zero.pending);
    assert_eq!(
        zero.info,
        PartitionInfo {
            store_id: client.store_id(),
            head: 0,
            through: 0,
            partitions: 0,
            hot_rows: 0,
            stored_frame_bytes: 0,
            packed_frame_bytes: 0,
            directory_bytes: 0,
        }
    );
    for i in 0..16 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 16, WAIT);
    assert_eq!(settled.options, Some(partition));
    assert!(!settled.pending);
    assert_eq!(settled.batches, 4);
    assert_eq!(settled.moved_transactions, 16);
    assert_eq!(settled.max_batch_transactions, 4);
    assert_eq!(settled.info.store_id, client.store_id());
    assert_eq!(settled.info.head, 16);
    assert_eq!(settled.info.through, 16);
    assert_eq!(settled.info.partitions, 4);
    assert_eq!(settled.info.hot_rows, 0);
    assert_eq!(
        settled.info.hot_rows,
        settled.info.head - settled.info.through
    );
    assert!(settled.info.stored_frame_bytes > 0);
    assert!(settled.info.packed_frame_bytes > 0);
    assert_eq!(
        settled.info.packed_frame_bytes, settled.info.stored_frame_bytes,
        "a fully drained store has packed every stored frame"
    );
    assert!(settled.info.directory_bytes > 0);
    assert!(settled.moved_bytes > 0);
    assert!(settled.moved_bytes <= settled.info.packed_frame_bytes);
    assert!(settled.decoded_bytes > 0);
    assert!(settled.max_batch_bytes > 0);
    assert!(settled.max_batch_bytes as u64 <= MAX_BATCH_BYTES as u64);
    assert!(settled.max_writer_us <= settled.writer_us);
    assert!((1..=4).contains(&settled.max_batch_transactions));

    let head = client.pin("main", None).unwrap();
    assert_eq!(head.sequence, 16);
    assert_latest(&mut client, &head, 16);
    let moved = client
        .point(
            &head,
            "doc/0",
            Selector::Exact(VersionId {
                transaction: 1,
                ordinal: 0,
            }),
        )
        .unwrap()
        .unwrap();
    assert_eq!(moved.version.operation.payload(), Some(payload(0).as_str()));
    server.stop();
}

#[test]
fn grouped_publication_wakes_the_worker_before_the_interval() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let partition = PartitionOptions {
        rows: 4,
        hot_rows: 8,
        interval_ms: 60_000,
    };
    let mut server =
        Running::created_partitioned(&socket, &root, 8, MaintenanceOptions::default(), partition);
    let barrier = Barrier::new(12);
    let receipts: Vec<Receipt> = thread::scope(|scope| {
        let handles: Vec<_> = (0..12)
            .map(|i| {
                let mut client = server.client();
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    client
                        .commit(&request(&format!("w{i}"), mutation(i)))
                        .unwrap()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    let mut sequences: Vec<u64> = receipts.iter().map(|receipt| receipt.sequence).collect();
    sequences.sort_unstable();
    assert_eq!(sequences, (1..=12).collect::<Vec<_>>());
    let mut reader = server.client();
    let stats = reader.commit_stats().unwrap();
    assert_eq!(stats.group_size, 8);
    assert_eq!(stats.requests, 12);
    assert_eq!(stats.positions, 12);
    assert_eq!(stats.rejected, 0);
    assert_eq!(stats.failed, 0);
    let settled = wait_partitions(&mut reader, WAIT, |status| {
        !status.pending && status.info.through == 4
    });
    assert_eq!(settled.batches, 1);
    assert_eq!(settled.info.head, 12);
    assert_eq!(settled.info.through, 4);
    assert_eq!(settled.info.partitions, 1);
    assert_eq!(settled.info.hot_rows, 8);
    assert_eq!(settled.moved_transactions, 4);
    assert_eq!(settled.max_batch_transactions, 4);
    server.stop();
}

#[test]
fn guarded_publication_wakes_the_worker_before_the_interval() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let partition = PartitionOptions {
        rows: 4,
        hot_rows: 8,
        interval_ms: 60_000,
    };
    let mut server =
        Running::created_partitioned(&socket, &root, 1, MaintenanceOptions::default(), partition);
    let mut client = server.client();
    for i in 0..12 {
        let entity = format!("g/{i}");
        let mut transaction = client.begin_transaction(&format!("g{i}")).unwrap();
        transaction
            .require(Condition::Absent {
                entity: entity.clone(),
            })
            .unwrap();
        transaction
            .write(put(&entity, "guarded", i as i64))
            .unwrap();
        let outcome = transaction.commit().unwrap();
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert_eq!(outcome.sequence, Some(i as u64 + 1));
    }
    assert_eq!(
        client.outcome("g0").unwrap().unwrap().status,
        TransactionStatus::Committed
    );
    let settled = wait_partitions(&mut client, WAIT, |status| {
        !status.pending && status.info.through == 4
    });
    assert_eq!(settled.batches, 1);
    assert_eq!(settled.info.head, 12);
    assert_eq!(settled.info.through, 4);
    assert_eq!(settled.info.partitions, 1);
    assert_eq!(settled.info.hot_rows, 8);
    assert_eq!(settled.moved_transactions, 4);
    server.stop();
}
