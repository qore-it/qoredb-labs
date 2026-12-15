use super::*;
use crate::{
    TierReadMode,
    backup::{BackupOptions, backup_bound, restore},
};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn frame(db: Store) -> Store {
    db.with_tier_reads(TierReadMode::Frame).unwrap()
}

fn backfill(db: &Store) -> Backfill {
    Backfill::prepare(db).unwrap().unwrap()
}

fn routed() -> (tempfile::TempDir, Store) {
    let (dir, db) = seed(RecoveryMode::Scan);
    let mut db = frame(db);
    transfer(&db).install(&mut db).unwrap();
    (dir, db)
}

fn first_file(dir: &tempfile::TempDir) -> PathBuf {
    fs::read_dir(dir.path().join("tier"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
}

#[test]
fn stale_backfill_cannot_change_coverage_and_old_snapshots_keep_their_route() {
    let (_dir, mut db) = seed(RecoveryMode::Scan);
    transfer(&db).install(&mut db).unwrap();
    transfer(&db).install(&mut db).unwrap();
    let mut db = frame(db);
    let old_snapshot = db.db.begin_read().unwrap();
    let old = Frames::open(&old_snapshot, db.tier.as_ref()).unwrap();
    let prepare = backfill(&db);
    let stale = backfill(&db);
    db.commit(&row(6)).unwrap();
    prepare.install(&mut db).unwrap();
    let partial = db.frame_index().unwrap();
    assert_eq!(
        (partial.head, partial.through, partial.external_through),
        (6, 2, 4)
    );
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.frame_index().unwrap(), partial);
    let tier = db.tier.as_ref().unwrap();
    let count = tier.reads();
    let old_first = old.sparse(1).unwrap();
    let new_snapshot = db.db.begin_read().unwrap();
    let new = Frames::open(&new_snapshot, Some(tier)).unwrap();
    let first = new.sparse(1).unwrap();
    assert_eq!(first.value(), old_first.value());
    let third = new.sparse(3).unwrap();
    assert_eq!(
        crate::frame::decode(third.value(), partial.store_id, 3)
            .unwrap()
            .request_id,
        "receipt-3"
    );
    let delta = tier.reads().since(count);
    assert_eq!((delta.frame_reads, delta.whole_reads), (1, 2));
    assert_eq!(delta.frame_bytes, first.value().len() as u64);
    assert_eq!(delta.whole_bytes, db.tier().unwrap().file_bytes);
}

#[test]
fn crash_during_backfill_or_new_transfer_never_separates_proofs_and_coverage() {
    if let Some(name) = std::env::var_os("QOREDB_PROOF_CRASH_DIR") {
        let root = Path::new(&name);
        let mut db = frame(
            Store::open_bound(
                root.join("db"),
                StoreOptions::default(),
                Some(&root.join("tier")),
            )
            .unwrap(),
        );
        let point = std::env::var("QOREDB_PROOF_CRASH_POINT")
            .unwrap()
            .parse()
            .unwrap();
        ABORT.set(point);
        if point < 4 {
            transfer(&db).install(&mut db).unwrap();
        } else {
            backfill(&db).install(&mut db).unwrap();
        }
        panic!("missed proof publication boundary");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for point in 1..=5 {
            let (dir, mut db) = seed(mode);
            if point >= 4 {
                transfer(&db).install(&mut db).unwrap();
            }
            let info = db.info().unwrap();
            drop(db);
            let output=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","partition::external::tests::proofs::crash_during_backfill_or_new_transfer_never_separates_proofs_and_coverage"])
                .env("QOREDB_PROOF_CRASH_DIR",dir.path()).env("QOREDB_PROOF_CRASH_POINT",point.to_string())
                .output().unwrap();
            assert_eq!(
                output.status.signal(),
                Some(6),
                "{mode:?} {point}: {output:?}"
            );
            let mut db = frame(
                Store::open_bound(
                    dir.path().join("db"),
                    StoreOptions::default(),
                    Some(&dir.path().join("tier")),
                )
                .unwrap(),
            );
            let p = db.frame_index().unwrap();
            assert_eq!(p.external_through, if point < 3 { 0 } else { 2 });
            assert_eq!(p.through, if matches!(point, 3 | 5) { 2 } else { 0 });
            while let Some(job) = Backfill::prepare(&db).unwrap() {
                job.install(&mut db).unwrap();
            }
            while let Some(job) = Transfer::prepare(&db).unwrap() {
                job.install(&mut db).unwrap();
            }
            assert_eq!(db.frame_index().unwrap().proof_bytes, 224);
            assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
            assert_eq!(db.info().unwrap(), info);
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
                    .unwrap()
                    .transactions,
                5
            );
        }
    }
}

#[test]
fn compressed_frame_charge_is_not_the_decoded_budget() {
    let (_dir, db) = seed(RecoveryMode::Scan);
    let mut db = frame(db);
    let before = db.info().unwrap().stored_frame_bytes;
    let mut request = row(6);
    let payload = "abcé".repeat(180_000);
    request.mutations[0].operation = Operation::Put {
        payload: payload.clone(),
    };
    db.commit(&request).unwrap();
    let stored = db.info().unwrap().stored_frame_bytes - before;
    assert!(stored < 16 * 1024);
    Batch::prepare(&db, 2, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    while let Some(batch) = Transfer::prepare(&db).unwrap() {
        batch.install(&mut db).unwrap();
    }
    let cut = db.pin(None).unwrap();
    let tier = db.tier.as_ref().unwrap();
    let initial = tier.reads();
    let result = db.point(cut, "key", Selector::Latest).unwrap().unwrap();
    let point = tier.reads().since(initial);
    assert_eq!(result.operation.payload(), Some(payload.as_str()));
    assert_eq!(
        (point.frame_reads, point.frame_bytes, point.whole_reads),
        (1, stored, 0)
    );
    let page = db.feed(cut, 5, PageLimits::default()).unwrap();
    assert!(page.decoded_bytes > payload.len());
    assert_eq!(page.items[0].events[0], result);
    assert_eq!(tier.reads().since(initial).whole_reads, 1);
}

#[test]
fn validly_reencoded_transaction_still_needs_its_catalog_digest() {
    let (dir, db) = routed();
    let cut = db.pin(Some(1)).unwrap();
    let mut tx = db
        .feed(cut, 0, PageLimits::default())
        .unwrap()
        .items
        .remove(0);
    tx.events[0].operation = Operation::Put {
        payload: "original 2".into(),
    };
    let new = crate::frame::encode(&tx, &crate::RuleCompression).unwrap();
    let file = first_file(&dir);
    let mut bytes = fs::read(&file).unwrap();
    assert_eq!(
        crate::frame::decode(&bytes[..new.len()], cut.store_id, 1)
            .unwrap()
            .sequence,
        1
    );
    bytes[..new.len()].copy_from_slice(&new);
    fs::write(file, bytes).unwrap();
    assert!(matches!(
        db.point(cut, "key", Selector::Latest),
        Err(Error::Corrupt("tier frame checksum mismatch"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn unselected_damage_is_not_hidden_from_whole_audit_or_backup() {
    let (dir, db) = routed();
    let file = first_file(&dir);
    let mut bytes = fs::read(&file).unwrap();
    let index = bytes.windows(10).position(|s| s == b"original 2").unwrap();
    bytes[index] ^= 1;
    fs::write(file, bytes).unwrap();
    let cut = db.pin(Some(1)).unwrap();
    let v = db.point(cut, "key", Selector::Latest).unwrap().unwrap();
    assert_eq!(v.operation.payload(), Some("original 1"));
    assert!(matches!(
        db.audit_page(cut, 0, PageLimits::default()),
        Err(Error::Corrupt("tier object checksum mismatch"))
    ));
    drop(db);
    let package = dir.path().join("bad");
    assert!(
        backup_bound(
            &dir.path().join("db"),
            &package,
            BackupOptions::default(),
            Some(&dir.path().join("tier"))
        )
        .is_err()
    );
    assert!(!package.exists());
}

#[test]
fn offsets_digests_and_bindings_are_checked_before_selective_io() {
    for variant in 0..6 {
        let (_dir, db) = routed();
        let cut = db.pin(Some(1)).unwrap();
        let tier = db.tier.as_ref().unwrap();
        let count = tier.reads();
        let write = db.begin_write().unwrap();
        {
            let mut packs = write.open_table(PACKS).unwrap();
            let mut raw = packs.get(2).unwrap().unwrap().value().to_vec();
            let start = crate::tier::LOCATOR_BYTES;
            match variant {
                0 => raw.truncate(start),
                1 => raw[start + 9] ^= 1,
                2 => raw[start + 4..start + 8].copy_from_slice(&u32::MAX.to_be_bytes()),
                3 => raw[start + 8..start + 12].fill(0),
                4 => raw[start + 8..start + 12].fill(255),
                _ => raw[start + 44..start + 48].fill(0),
            }
            if variant >= 3 {
                let n = raw.len() - 32;
                let mut digest = Sha256::new();
                digest.update(b"qoredb/tier-proof/v1");
                digest.update(cut.store_id.0);
                digest.update(2u64.to_be_bytes());
                digest.update(&raw[..n]);
                raw[n..].copy_from_slice(&digest.finalize());
            }
            packs.insert(2, raw.as_slice()).unwrap();
        }
        write.commit().unwrap();
        assert!(matches!(
            db.point(cut, "key", Selector::Latest),
            Err(Error::Corrupt(_))
        ));
        let io = tier.reads().since(count);
        assert_eq!((io.frame_reads, io.whole_reads), (0, 0));
    }
}

#[test]
fn whole_verification_detects_a_rebound_but_incorrect_proof() {
    let (dir, db) = routed();
    let cut = db.pin(None).unwrap();
    let write = db.begin_write().unwrap();
    {
        let mut packs = write.open_table(PACKS).unwrap();
        let mut raw = packs.get(2).unwrap().unwrap().value().to_vec();
        raw[crate::tier::LOCATOR_BYTES + 12] ^= 1;
        let n = raw.len() - 32;
        let mut hash = Sha256::new();
        hash.update(b"qoredb/tier-proof/v1");
        hash.update(cut.store_id.0);
        hash.update(2u64.to_be_bytes());
        hash.update(&raw[..n]);
        raw[n..].copy_from_slice(&hash.finalize());
        packs.insert(2, raw.as_slice()).unwrap();
    }
    write.commit().unwrap();
    assert!(matches!(
        db.audit_page(cut, 0, PageLimits::default()),
        Err(Error::Corrupt("tier proof differs from verified object"))
    ));
    drop(db);
    assert!(
        Store::open_bound(
            dir.path().join("db"),
            StoreOptions::default(),
            Some(&dir.path().join("tier"))
        )
        .is_err()
    );
}

#[test]
fn changed_binding_cannot_publish_a_prepared_frame_index() {
    let (dir, mut db) = seed(RecoveryMode::Scan);
    transfer(&db).install(&mut db).unwrap();
    let mut db = frame(db);
    let job = backfill(&db);
    let file = first_file(&dir);
    let before = fs::read(&file).unwrap();
    let old = dir.path().join("old");
    fs::rename(&file, &old).unwrap();
    fs::write(&file, before).unwrap();
    assert!(matches!(job.install(&mut db), Err(Error::Corrupt(_))));
    drop(db);
    let db = Store::open_bound(
        dir.path().join("db"),
        StoreOptions::default(),
        Some(&dir.path().join("tier")),
    )
    .unwrap();
    assert_eq!(db.frame_index().unwrap().through, 0);
    assert_eq!(db.tier().unwrap().through, 2);
}

#[test]
fn portable_backup_retracts_partial_and_complete_proof_prefixes() {
    for complete in [false, true] {
        let (dir, mut db) = routed();
        if !complete {
            db = db.with_tier_reads(TierReadMode::Whole).unwrap();
        }
        transfer(&db).install(&mut db).unwrap();
        assert_eq!(
            db.frame_index().unwrap().through,
            if complete { 4 } else { 2 }
        );
        let cut = db.pin(None).unwrap();
        let before = db.feed(cut, 0, PageLimits::default()).unwrap();
        drop(db);
        let package = dir.path().join("package");
        let restored = dir.path().join("copy");
        backup_bound(
            &dir.path().join("db"),
            &package,
            BackupOptions::default(),
            Some(&dir.path().join("tier")),
        )
        .unwrap();
        fs::rename(dir.path().join("tier"), dir.path().join("offline")).unwrap();
        restore(&package, &restored, BackupOptions::default()).unwrap();
        let db = Store::open(restored, StoreOptions::default()).unwrap();
        assert_eq!(db.frame_index().unwrap().proof_bytes, 0);
        assert_eq!(db.tier().unwrap().through, 0);
        assert_eq!(db.partitions().unwrap().through, 4);
        assert_eq!(
            db.feed(cut, 0, PageLimits::default()).unwrap().items,
            before.items
        );
    }
}
