use super::*;
use crate::{
    CommitRequest, Mutation, Operation, PageLimits, RecoveryMode, Selector, StoreOptions, frame,
    read::feed_snapshot,
};
use std::{cell::Cell, os::unix::process::ExitStatusExt, process::Command};
mod compact;
mod packing;

fn row(i: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("row-{i}"),
        mutations: vec![Mutation {
            entity: "shared".into(),
            event_time: Some(2),
            operation: Operation::Put {
                payload: format!("original {i}"),
            },
        }],
    }
}

fn sample(n: u64) -> (tempfile::TempDir, Store) {
    let parent = tempfile::tempdir().unwrap();
    let mut db = Store::create(parent.path().join("db"), StoreOptions::default()).unwrap();
    for i in 1..=n {
        db.commit(&row(i)).unwrap();
    }
    (parent, db)
}

fn batch(db: &Store, rows: usize) -> Batch {
    Batch::prepare(db, rows, 0).unwrap().unwrap()
}

#[test]
fn old_snapshot_keeps_originals_new_snapshot_has_only_the_sealed_ranges() {
    let (_dir, mut db) = sample(6);
    let cut = db.pin(None).unwrap();
    let original = db.db.begin_read().unwrap();
    let first = batch(&db, 3);
    db.commit(&row(7)).unwrap();
    let info = db.info().unwrap();
    first.install(&mut db).unwrap();
    let mid = db.db.begin_read().unwrap();
    batch(&db, 4).install(&mut db).unwrap();
    let latest = db.db.begin_read().unwrap();
    assert_eq!(db.info().unwrap(), info);
    assert_eq!(
        db.partitions().unwrap().packed_frame_bytes,
        info.stored_frame_bytes
    );
    let expected = db.feed(cut, 0, PageLimits::default()).unwrap();
    let old = original.open_table(FRAMES).unwrap();
    for (snapshot, hot, sealed) in [(&original, 6, 0), (&mid, 4, 1), (&latest, 0, 2)] {
        let view = Frames::open(snapshot, None).unwrap();
        assert_eq!(view.hot.len().unwrap(), hot);
        assert_eq!(
            view.cold.as_ref().map_or(0, |c| c.packs.len().unwrap()),
            sealed
        );
        for i in 1..=6 {
            assert_eq!(
                view.get(i).unwrap().value(),
                old.get(i).unwrap().unwrap().value()
            );
        }
        let page = feed_snapshot(snapshot, None, None, cut, 0, PageLimits::default()).unwrap();
        assert_eq!(
            (page.items, page.decoded_bytes),
            (expected.items.clone(), expected.decoded_bytes)
        );
    }
    db.commit(&row(8)).unwrap();
    assert_eq!(db.partitions().unwrap().hot_rows, 1);
    assert!(Batch::prepare(&db, 1, 1).unwrap().is_none());
}

#[test]
fn co_written_winner_stays_deleted_across_ranges_and_index_rebuild() {
    let (_dir, mut db) = sample(0);
    let mut joint = row(1);
    joint.mutations.push(Mutation {
        entity: "sibling".into(),
        event_time: Some(12),
        operation: Operation::Put {
            payload: "uncommon".into(),
        },
    });
    let receipt = db.commit(&joint).unwrap();
    let live = db.pin(None).unwrap();
    let mut removal = row(2);
    removal.mutations[0].entity = "sibling".into();
    removal.mutations[0].event_time = Some(19);
    removal.mutations[0].operation = Operation::Delete {
        reason: "withdrawn".into(),
    };
    db.commit(&removal).unwrap();
    let deleted = db.pin(None).unwrap();
    let expected = db.deleted_content(deleted, "sibling").unwrap().unwrap();
    let prior = expected.1.as_ref().unwrap();
    assert_eq!(prior.id.ordinal, 1);
    assert_eq!(prior.operation.payload(), Some("uncommon"));
    assert_eq!(expected.0.prior_live, Some(prior.id));
    db.index_text(None).unwrap();
    for _ in 0..2 {
        batch(&db, 1).install(&mut db).unwrap();
        assert_eq!(db.commit(&joint).unwrap(), receipt);
        assert_eq!(
            db.deleted_content(deleted, "sibling").unwrap().unwrap(),
            expected
        );
        let old = db
            .point(deleted, "sibling", Selector::EventTime(18))
            .unwrap();
        assert_eq!(old.as_ref(), Some(prior));
    }
    let mut restoration = removal;
    restoration.request_id = "restore".into();
    restoration.mutations[0].operation = Operation::Restore {
        payload: "replacement".into(),
    };
    db.commit(&restoration).unwrap();
    let latest = db.pin(None).unwrap();
    assert!(db.deleted_content(latest, "sibling").unwrap().is_none());
    let latest_version = db
        .point(latest, "sibling", Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(latest_version.predecessor, Some(expected.0.id));
    assert_eq!(latest_version.operation.payload(), Some("replacement"));
    let before = db.partitions().unwrap();
    assert!(db.rebuild_text_index(None).unwrap().complete);
    assert_eq!(db.partitions().unwrap(), before);
    for (cut, hits) in [(live, 1), (deleted, 0), (latest, 0)] {
        for scan in [false, true] {
            let page = db
                .search(
                    cut,
                    "uncommon",
                    &crate::SearchOptions {
                        scan,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(page.total_hits, hits);
        }
    }
    assert_eq!(
        db.audit_page(latest, 0, PageLimits::default())
            .unwrap()
            .events,
        4
    );
}

#[test]
fn stale_or_foreign_preparation_does_not_move_any_other_frame() {
    let (_dir, mut db) = sample(4);
    let (_other, mut other) = sample(4);
    assert!(matches!(
        batch(&db, 2).install(&mut other),
        Err(Error::Invalid(_))
    ));
    assert_eq!(other.partitions().unwrap().partitions, 0);
    let stale = batch(&db, 3);
    batch(&db, 2).install(&mut db).unwrap();
    let before = db.partitions().unwrap();
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.partitions().unwrap(), before);
    assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
}

#[test]
fn changed_source_rolls_back_already_removed_rows() {
    let (_dir, mut db) = sample(4);
    let prepared = batch(&db, 4);
    let tx = db.begin_write().unwrap();
    tx.open_table(FRAMES)
        .unwrap()
        .insert(4, b"altered".as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(prepared.install(&mut db), Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    let read = db.db.begin_read().unwrap();
    let frames = Frames::open(&read, None).unwrap();
    assert_eq!(frames.hot.len().unwrap(), 4);
    assert!(frames.cold.is_none());
    assert!(read.open_table(PACKS).is_err());
}

#[test]
fn resealed_wrong_body_is_not_moved_over_a_valid_request_binding() {
    let (_dir, db) = sample(2);
    let mut group = db
        .feed(db.pin(None).unwrap(), 1, PageLimits::default())
        .unwrap()
        .items
        .remove(0);
    group.events[0].operation = Operation::Put {
        payload: "different".into(),
    };
    let changed = frame::encode(&group, &crate::RuleCompression).unwrap();
    let tx = db.begin_write().unwrap();
    tx.open_table(FRAMES)
        .unwrap()
        .insert(2, changed.as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(Batch::prepare(&db, 2, 0), Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn damaged_directory_or_body_never_uses_a_shadow_row() {
    for directory in [true, false] {
        let (_dir, mut db) = sample(3);
        let old = db.db.begin_read().unwrap();
        batch(&db, 2).install(&mut db).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut cold = tx.open_table(PACKS).unwrap();
            let mut bytes = cold.get(2).unwrap().unwrap().value().to_vec();
            let at = if directory { bytes.len() - 1 } else { 15 };
            bytes[at] ^= 1;
            cold.insert(2, bytes.as_slice()).unwrap();
            let shadow = old.open_table(FRAMES).unwrap().get(1).unwrap().unwrap();
            tx.open_table(FRAMES)
                .unwrap()
                .insert(1, shadow.value())
                .unwrap();
        }
        tx.commit().unwrap();
        let cut = db.pin(Some(1)).unwrap();
        assert!(matches!(
            db.point(cut, "shared", Selector::Latest),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn missing_route_or_marker_cannot_be_mistaken_for_an_unpartitioned_store() {
    for missing in [LAYOUT_KEY, 0] {
        let (dir, mut db) = sample(4);
        batch(&db, 2).install(&mut db).unwrap();
        let tx = db.begin_write().unwrap();
        if missing == LAYOUT_KEY {
            tx.open_table(METADATA).unwrap().remove(LAYOUT_KEY).unwrap();
        } else {
            tx.open_table(PACKS).unwrap().remove(2).unwrap();
        }
        tx.commit().unwrap();
        drop(db);
        assert!(matches!(
            Store::open(dir.path().join("db"), StoreOptions::default()),
            Err(Error::Corrupt(_))
        ));
    }
}

#[test]
fn a_resealed_middle_directory_cannot_falsify_cumulative_cost() {
    let (_dir, mut db) = sample(6);
    batch(&db, 2).install(&mut db).unwrap();
    let mut wrong = db.partitions().unwrap();
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    let snapshot = db.db.begin_read().unwrap();
    let hot = snapshot.open_table(FRAMES).unwrap();
    for i in 3..=4 {
        body.extend_from_slice(hot.get(i).unwrap().unwrap().value());
        offsets.push(body.len() as u32);
    }
    wrong.packed_frame_bytes += 1;
    Prefix {
        id: wrong.store_id,
        through: 2,
        partitions: 1,
        bytes: wrong.packed_frame_bytes,
    }
    .seal(&mut body, &offsets)
    .unwrap();
    batch(&db, 2).install(&mut db).unwrap();
    batch(&db, 2).install(&mut db).unwrap();
    let tx = db.begin_write().unwrap();
    tx.open_table(PACKS)
        .unwrap()
        .insert(4, body.as_slice())
        .unwrap();
    tx.commit().unwrap();
    let cut = db.pin(None).unwrap();
    assert_eq!(
        db.feed(cut, 0, PageLimits::default()).unwrap().items.len(),
        6
    );
    assert!(matches!(
        db.audit_page(cut, 2, PageLimits::default()),
        Err(Error::Corrupt("partition chain mismatch"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn large_singletons_and_compressed_frames_obey_both_budgets() {
    let (_dir, mut db) = sample(0);
    struct Never;
    impl crate::CompressionPolicy for Never {
        fn try_compress(&self, _: &[u8]) -> bool {
            false
        }
    }
    let mut large = row(1);
    large.mutations[0].operation = Operation::Put {
        payload: "z".repeat(90_000),
    };
    db.commit_with_policy(&large, &Never).unwrap();
    for i in 2..=4 {
        let mut request = row(i);
        request.mutations = (0..3)
            .map(|v| Mutation {
                entity: format!("many/{v}"),
                operation: Operation::Put {
                    payload: "x".repeat(crate::MAX_VALUE_BYTES),
                },
                event_time: None,
            })
            .collect();
        db.commit(&request).unwrap();
    }
    let single = batch(&db, 4);
    assert_eq!(single.rows(), 1);
    assert!(single.moved_bytes() > format::TARGET_BYTES as u64);
    single.install(&mut db).unwrap();
    let compressed = batch(&db, 3);
    assert_eq!(compressed.rows(), 2);
    assert!(compressed.moved_bytes() < format::TARGET_BYTES as u64);
    assert!((6 * 1024 * 1024..=crate::MAX_FRAME_BYTES).contains(&compressed.decoded));
    compressed.install(&mut db).unwrap();
    assert_eq!(db.partitions().unwrap().hot_rows, 1);
    let cut = db.pin(None).unwrap();
    let page = db.audit_page(cut, 0, PageLimits::default()).unwrap();
    assert_eq!((page.events, page.next), (7, Some(3)));
    let rest = db.audit_page(cut, 3, PageLimits::default()).unwrap();
    assert_eq!((rest.events, rest.next), (3, None));
}

thread_local! {
    static ABORT: Cell<Option<bool>> = const {Cell::new(None)};
}

pub(super) fn crash(after: bool) {
    if ABORT.get() == Some(after) {
        std::process::abort();
    }
}

#[test]
fn crash_on_either_side_of_route_publication() {
    let options = StoreOptions::default();
    if let Some(path) = std::env::var_os("QOREDB_TEST_PARTITION_PATH") {
        let mut db = Store::open(path, options).unwrap();
        ABORT.set(Some(
            std::env::var("QOREDB_TEST_PARTITION_AFTER").unwrap() == "true",
        ));
        batch(&db, 2).install(&mut db).unwrap();
        panic!("missed route publication boundary");
    }
    for mode in [RecoveryMode::AllocatorSnapshot, RecoveryMode::Scan] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("store");
            let mut db = Store::create_with_recovery(&root, options, mode).unwrap();
            for i in 1..=5 {
                db.commit(&row(i)).unwrap();
            }
            batch(&db, 2).install(&mut db).unwrap();
            let info = db.info().unwrap();
            drop(db);
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "partition::tests::crash_on_either_side_of_route_publication",
                ])
                .env("QOREDB_TEST_PARTITION_PATH", &root)
                .env("QOREDB_TEST_PARTITION_AFTER", after.to_string())
                .output()
                .unwrap();
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
            let mut db = Store::open(&root, options).unwrap();
            let moved = db.partitions().unwrap();
            assert_eq!(moved.through, if after { 4 } else { 2 });
            assert_eq!(moved.partitions, moved.through / 2);
            assert_eq!(db.info().unwrap(), info);
            assert_eq!(db.commit(&row(3)).unwrap().sequence, 3);
            batch(&db, moved.hot_rows as usize)
                .install(&mut db)
                .unwrap();
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
                    .unwrap()
                    .transactions,
                5
            );
            assert_eq!(
                db.partitions().unwrap().packed_frame_bytes,
                info.stored_frame_bytes
            );
        }
    }
}
