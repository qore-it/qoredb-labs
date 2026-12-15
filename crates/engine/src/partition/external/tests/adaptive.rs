use super::*;
use crate::{DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, TierReadMode, VersionId};

fn routed() -> (tempfile::TempDir, Store) {
    let (dir, db) = seed(RecoveryMode::Scan);
    let mut db = db.with_tier_reads(TierReadMode::Auto).unwrap();
    transfer(&db).install(&mut db).unwrap();
    (dir, db)
}

fn object(dir: &tempfile::TempDir) -> std::path::PathBuf {
    fs::read_dir(dir.path().join("tier"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
}

fn lookup(db: &Store, seq: u64) -> crate::Version {
    let answer = db
        .point(
            db.pin(None).unwrap(),
            "key",
            Selector::Exact(VersionId {
                transaction: seq,
                ordinal: 0,
            }),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        answer.operation.payload(),
        Some(format!("original {seq}").as_str())
    );
    answer
}

#[test]
fn demand_uses_original_digest_not_a_stored_answer() {
    let (dir, db) = routed();
    let before = db.tier_cache().unwrap();
    assert_eq!(before.budget_bytes, DEFAULT_TIER_CACHE_BYTES);
    let cut = db.pin(Some(1)).unwrap();
    let mut group = db
        .feed(cut, 0, PageLimits::default())
        .unwrap()
        .items
        .remove(0);
    assert_eq!(db.tier_cache().unwrap(), before);
    lookup(&db, 2);
    assert_eq!(db.tier_cache().unwrap().misses, 1);
    group.events[0].operation = Operation::Put {
        payload: "original 9".into(),
    };
    let altered = crate::frame::encode(&group, &crate::RuleCompression).unwrap();
    let path = object(&dir);
    let mut bytes = fs::read(&path).unwrap();
    assert!(crate::frame::decode(&bytes[..altered.len()], cut.store_id, 1).is_ok());
    bytes[..altered.len()].copy_from_slice(&altered);
    fs::write(path, bytes).unwrap();
    assert!(matches!(
        db.point(cut, "key", Selector::Latest),
        Err(Error::Corrupt("tier frame checksum mismatch"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn deletion_and_replacement_of_warm_objects_are_not_absence() {
    for removed in [true, false] {
        let (dir, db) = routed();
        let cut = db.pin(Some(2)).unwrap();
        lookup(&db, 1);
        let path = object(&dir);
        if removed {
            fs::remove_file(path).unwrap();
        } else {
            fs::write(path, b"truncated").unwrap();
        }
        assert!(matches!(
            db.point(cut, "key", Selector::Latest),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn damaged_cached_record_is_not_a_silent_whole_read() {
    let (dir, db) = routed();
    let tier = db.tier.as_ref().unwrap();
    let loc = Locator::new(&fs::read(object(&dir)).unwrap());
    let cut = db.pin(Some(2)).unwrap();
    let key = CacheKey(cut.store_id.0, 2, loc);
    let cache = tier.cache().unwrap();
    let mut forged = vec![0; 188];
    forged[..76].copy_from_slice(&loc.encode());
    cache.learn(key, 2, 188, || Ok(forged)).unwrap();
    let before = tier.reads();
    assert!(matches!(
        db.point(cut, "key", Selector::Latest),
        Err(Error::Corrupt(_))
    ));
    let delta = tier.reads().since(before);
    assert_eq!((delta.whole_reads, delta.frame_reads), (0, 0));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn adaptive_hits_cannot_replace_whole_object_audit() {
    let (dir, db) = routed();
    lookup(&db, 1);
    let path = object(&dir);
    let mut bytes = fs::read(&path).unwrap();
    let start = bytes.windows(10).position(|s| s == b"original 2").unwrap();
    bytes[start] ^= 1;
    fs::write(path, bytes).unwrap();
    lookup(&db, 1);
    assert_eq!(db.tier_cache().unwrap().hits, 1);
    let cut = db.pin(Some(1)).unwrap();
    assert!(matches!(
        db.audit_page(cut, 0, Default::default()),
        Err(Error::Corrupt("tier object checksum mismatch"))
    ));
}

#[test]
fn existing_proofs_win_and_new_auto_transfers_stay_unindexed() {
    let (_dir, db) = seed(RecoveryMode::AllocatorSnapshot);
    let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    transfer(&db).install(&mut db).unwrap();
    let mut db = db.with_tier_cache(188).unwrap();
    transfer(&db).install(&mut db).unwrap();
    let index = db.frame_index().unwrap();
    assert_eq!((index.through, index.external_through), (2, 4));
    let cache = db.tier_cache().unwrap();
    let tier = db.tier.as_ref().unwrap();
    let start = tier.reads();
    lookup(&db, 1);
    lookup(&db, 2);
    lookup(&db, 5);
    assert_eq!(db.tier_cache().unwrap(), cache);
    lookup(&db, 3);
    lookup(&db, 4);
    let io = tier.reads().since(start);
    assert_eq!((io.whole_reads, io.frame_reads), (1, 3));
    let paid = db.tier_cache().unwrap();
    assert_eq!((paid.resident_bytes, paid.hits, paid.misses), (188, 1, 1));
    assert_eq!(db.frame_index().unwrap(), index);
    let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    assert_eq!(db.tier_cache().unwrap().resident_bytes, 0);
    let rest = Backfill::prepare(&db).unwrap().unwrap();
    assert_eq!(rest.rows(), 2);
    rest.install(&mut db).unwrap();
    assert_eq!(db.frame_index().unwrap().through, 4);
}

#[test]
fn switching_policy_retires_prepared_durable_work() {
    let (_dir, db) = seed(RecoveryMode::Scan);
    let db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    let movement = transfer(&db);
    let mut db = db.with_tier_cache(256).unwrap();
    assert!(matches!(movement.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.tier().unwrap().through, 0);
    transfer(&db).install(&mut db).unwrap();
    let db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    let job = Backfill::prepare(&db).unwrap().unwrap();
    let mut db = db.with_tier_cache(256).unwrap();
    assert!(matches!(job.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.frame_index().unwrap().through, 0);
    lookup(&db, 1);
    assert_eq!(db.tier_cache().unwrap().admissions, 1);
}

#[test]
fn budget_is_explicit_and_empty_or_oversized_configurations_are_refused() {
    let (dir, db) = seed(RecoveryMode::Scan);
    drop(db);
    let path = dir.path().join("db");
    for n in [0, MAX_TIER_CACHE_BYTES + 1, usize::MAX] {
        let db = Store::open_bound(
            &path,
            StoreOptions::default(),
            Some(&dir.path().join("tier")),
        )
        .unwrap();
        assert!(matches!(db.with_tier_cache(n), Err(Error::Invalid(_))));
    }
    let db = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(matches!(db.with_tier_cache(1), Err(Error::Invalid(_))));
}

#[test]
fn singleton_or_oversized_requests_bypass_without_displacing_a_live_proof() {
    let (_dir, db) = seed(RecoveryMode::Scan);
    let mut db = db.with_tier_cache(188).unwrap();
    Batch::prepare(&db, 1, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    for n in 6..=8 {
        db.commit(&row(n)).unwrap();
    }
    Batch::prepare(&db, 3, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    while let Some(t) = Transfer::prepare(&db).unwrap() {
        t.install(&mut db).unwrap();
    }
    for n in [1, 5, 6, 5, 8, 2] {
        lookup(&db, n);
    }
    let s = db.tier_cache().unwrap();
    assert_eq!(
        (s.oversized, s.singletons, s.admissions, s.evictions),
        (2, 2, 1, 0)
    );
    assert_eq!((s.misses, s.hits, s.resident_bytes), (5, 1, 188));
}
