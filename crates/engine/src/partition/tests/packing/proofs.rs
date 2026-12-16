use super::*;
use std::path::PathBuf;

fn routed(mode: TierReadMode, shared: bool) -> (tempfile::TempDir, Store) {
    let (dir, mut db) = setup();
    for rows in [3, 5] {
        staged(&db, rows).install(&mut db).unwrap();
    }
    drop(db);
    let tier = dir.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let mut db = Store::open_bound(dir.path().join("db"), Default::default(), Some(&tier))
        .unwrap()
        .with_tier_reads(mode)
        .unwrap();
    if shared {
        db = db.with_shared_proofs().unwrap();
    }
    while let Some(t) = Transfer::prepare(&db).unwrap() {
        t.install(&mut db).unwrap();
    }
    (dir, db)
}

fn object(dir: &tempfile::TempDir, rows: u32) -> PathBuf {
    fs::read_dir(dir.path().join("tier"))
        .unwrap()
        .map(|x| x.unwrap().path())
        .find(|path| {
            let b = fs::read(path).unwrap();
            b[b.len() - 36..b.len() - 32] == rows.to_be_bytes()
        })
        .unwrap()
}

fn sizes(file: &std::path::Path, rows: usize) -> Vec<u64> {
    let raw = fs::read(file).unwrap();
    let tail = raw.len() - 80;
    let mut prev = 0;
    raw[tail - rows * 4..tail]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| {
            let end = u32::from_be_bytes(*b) as u64;
            let n = end - prev;
            prev = end;
            n
        })
        .collect()
}

fn verify(db: &Store, n: u64) {
    assert_eq!(
        value(db, n).unwrap(),
        request(n).mutations[0].operation.payload().unwrap()
    );
}

#[test]
fn variable_widths_charge_the_record_that_was_actually_looked_up() {
    for shared in [false, true] {
        let (dir, mut db) = routed(TierReadMode::Frame, shared);
        let a = sizes(&object(&dir, 3), 3);
        let b = sizes(&object(&dir, 5), 5);
        let zero = db.tier_proofs().unwrap();
        assert_eq!(
            (zero.head, zero.through, zero.shared, zero.frame_reads),
            (8, 8, shared, 0)
        );
        for n in [3, 6, 7, 3, 1] {
            verify(&db, n);
        }
        let seen = db.tier_proofs().unwrap();
        let anchors = 2 * a[0] + b[0] + b[1];
        let missed = if shared { 0 } else { 2 * (224 + 296) };
        assert_eq!((seen.anchor_reads, seen.anchor_bytes), (4, anchors));
        assert_eq!(seen.frame_bytes, anchors + 2 * a[2] + b[2] + b[3] + a[0]);
        assert_eq!(seen.frame_reads, 9);
        assert_eq!(seen.catalog_lookups, if shared { 5 } else { 9 });
        assert_eq!(seen.catalog_bytes, 3 * 224 + 2 * 296 + missed);
        assert_eq!(seen.reuses, if shared { 4 } else { 0 });
        assert_eq!(seen.reused_bytes, 2 * (224 + 296) - missed);
        assert_eq!((seen.cache_lookups, seen.cache_bytes), (0, 0));
        let pin = db.pin(None).unwrap();
        assert_eq!(db.feed(pin, 0, Default::default()).unwrap().items.len(), 8);
        assert_eq!(
            db.audit_page(pin, 0, Default::default())
                .unwrap()
                .transactions,
            8
        );
        assert_eq!(db.tier_proofs().unwrap(), seen);
        assert_eq!(db.commit(&request(3)).unwrap().sequence, 3);
        let retried = db.tier_proofs().unwrap();
        assert_eq!(retried.frame_reads, 11);
        assert_eq!(retried.anchor_bytes, anchors + a[0]);
        assert_eq!(
            retried.catalog_bytes,
            seen.catalog_bytes + if shared { 224 } else { 448 }
        );
    }
}

#[test]
fn a_transient_hit_keeps_only_one_proof_and_charges_both_distinct_spans() {
    for shared in [false, true] {
        let (dir, db) = routed(TierReadMode::Auto, shared);
        let file = object(&dir, 3);
        let a = sizes(&file, 3);
        let len = fs::metadata(file).unwrap().len();
        let db = db.with_tier_cache(296).unwrap();
        let zero = db.tier_proofs().unwrap();
        assert_eq!(zero.through, 0);
        verify(&db, 3);
        assert_eq!(db.tier_proofs().unwrap(), zero);
        let first = db.tier_cache().unwrap();
        assert_eq!(
            (first.misses, first.resident_bytes, first.hits),
            (1, 224, 0)
        );
        for _ in 0..2 {
            verify(&db, 3);
        }
        let seen = db.tier_proofs().unwrap();
        let hits = if shared { 2 } else { 4 };
        assert_eq!((seen.frame_reads, seen.anchor_reads), (4, 2));
        assert_eq!(seen.anchor_bytes, 2 * a[0]);
        assert_eq!(seen.frame_bytes, 2 * (a[0] + a[2]));
        assert_eq!((seen.catalog_lookups, seen.catalog_bytes), (0, 0));
        assert_eq!((seen.cache_lookups, seen.cache_bytes), (hits, 224 * hits));
        assert_eq!(
            (seen.reuses, seen.reused_bytes),
            (4 - hits, (4 - hits) * 224)
        );
        let cache = db.tier_cache().unwrap();
        assert_eq!(cache.hits, hits);
        assert_eq!(cache.saved_bytes, len * hits - seen.frame_bytes);
        verify(&db, 6);
        verify(&db, 3);
        assert_eq!(db.tier_cache().unwrap().evictions, 2);
        assert_eq!(db.tier_proofs().unwrap(), seen);
    }
}

#[test]
fn an_old_snapshot_does_not_borrow_a_later_directory_or_another_policy() {
    let (_dir, db) = routed(TierReadMode::Whole, false);
    let mut db = db
        .with_tier_reads(TierReadMode::Frame)
        .unwrap()
        .with_shared_proofs()
        .unwrap();
    let before = db.db.begin_read().unwrap();
    let original = Frames::open(&before, db.tier.as_ref()).unwrap();
    Backfill::prepare(&db)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    let partial = db.db.begin_read().unwrap();
    let first = Frames::open(&partial, db.tier.as_ref()).unwrap();
    Backfill::prepare(&db)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    let db = db.with_tier_reads(TierReadMode::Auto).unwrap();
    let all = db.db.begin_read().unwrap();
    let both = Frames::open(&all, db.tier.as_ref()).unwrap();
    let start = db.tier.as_ref().unwrap().reads();
    for n in [3, 6] {
        let expected = original.sparse(n).unwrap();
        assert_eq!(first.sparse(n).unwrap().value(), expected.value());
        assert_eq!(both.sparse(n).unwrap().value(), expected.value());
    }
    let delta = db.tier.as_ref().unwrap().reads().since(start);
    assert_eq!((delta.whole_reads, delta.frame_reads), (3, 6));
    let counts = db.tier_proofs().unwrap();
    assert_eq!(
        (counts.catalog_lookups, counts.reuses, counts.cache_lookups),
        (3, 3, 0)
    );
    assert_eq!(counts.reused_bytes, 224 * 2 + 296);
    assert!(counts.shared);
    let db = db.with_tier_reads(TierReadMode::Whole).unwrap();
    assert!(!db.tier_proofs().unwrap().shared);
    assert!(matches!(db.with_shared_proofs(), Err(Error::Invalid(_))));
    let (_dir, local) = setup();
    assert!(matches!(local.with_shared_proofs(), Err(Error::Invalid(_))));
}

#[test]
fn a_valid_child_does_not_authorize_a_damaged_anchor() {
    for mode in [TierReadMode::Frame, TierReadMode::Auto] {
        for child in [false, true] {
            let (dir, db) = routed(mode, true);
            verify(&db, 3);
            let path = object(&dir, 3);
            let size = sizes(&path, 3);
            let mut raw = fs::read(&path).unwrap();
            let start = if child { size[0] + size[1] } else { 0 };
            raw[start as usize + 13] ^= 1;
            fs::write(path, raw).unwrap();
            verify(&db, 2);
            let tier = db.tier.as_ref().unwrap();
            let before = tier.reads();
            assert!(matches!(
                value(&db, 3),
                Err(Error::Corrupt("tier frame checksum mismatch"))
            ));
            let delta = tier.reads().since(before);
            assert_eq!(
                (delta.whole_reads, delta.frame_reads),
                (0, u64::from(!child))
            );
            assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        }
    }
}

#[test]
fn a_proof_is_not_cached_across_snapshot_changes_or_used_for_audit() {
    let (_dir, db) = routed(TierReadMode::Frame, true);
    let old = db.db.begin_read().unwrap();
    let read = Frames::open(&old, db.tier.as_ref()).unwrap();
    verify(&db, 3);
    let write = db.begin_write().unwrap();
    {
        let mut table = write.open_table(PACKS).unwrap();
        let mut raw = table.get(3).unwrap().unwrap().value().to_vec();
        raw[88] ^= 1;
        table.insert(3, raw.as_slice()).unwrap();
    }
    write.commit().unwrap();
    assert!(read.sparse(3).is_ok());
    assert!(matches!(
        value(&db, 3),
        Err(Error::Corrupt("tier proof binding mismatch"))
    ));
    let (dir, db) = routed(TierReadMode::Frame, true);
    let file = object(&dir, 3);
    let a = sizes(&file, 3);
    let mut bytes = fs::read(&file).unwrap();
    bytes[a[0] as usize + 11] ^= 1;
    fs::write(file, bytes).unwrap();
    verify(&db, 3);
    let pin = db.pin(None).unwrap();
    assert!(matches!(
        db.audit_page(pin, 0, Default::default()),
        Err(Error::Corrupt("tier object checksum mismatch"))
    ));
}
