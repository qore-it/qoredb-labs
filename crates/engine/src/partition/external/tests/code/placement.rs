use super::*;
use crate::{CodePlacement, CodePlacementStatus};
use sha2::{Digest, Sha256};

fn bind(root: &Path, mode: CodePlacement) -> Store {
    open(root, TierReadMode::Frame)
        .unwrap()
        .with_code_placement(mode)
        .unwrap()
}

fn assert_layout(p: CodePlacementStatus, mode: CodePlacement, lengths: &[usize]) {
    assert_eq!(p.mode, mode);
    assert!(p.enabled);
    assert_eq!(p.durable, !lengths.is_empty());
    assert_eq!(p.marker_bytes, if lengths.is_empty() { 0 } else { 108 });
    assert_eq!(p.external_ranges, lengths.len() as u64);
    let mut bins = [0u64; 8];
    let mut slots = [0u64; 8];
    let mut pairs = [[0u64; 8]; 8];
    let mut odd = 0u64;
    for (i, n) in lengths.iter().copied().enumerate() {
        let h = n.div_ceil(2) as u64;
        let row = if mode == CodePlacement::Cycle {
            i % 8
        } else {
            (0..8).min_by_key(|&k| bins[k]).unwrap()
        };
        bins[row] += h;
        odd += (n % 2) as u64;
        let assignment = [0, 9, 10, 3, 12, 5, 6, 15][row];
        let members: [usize; 4] = std::array::from_fn(|g| 2 * g + ((assignment >> g) & 1));
        for a in members {
            slots[a] += h;
            for b in members {
                if a != b {
                    pairs[a][b] += h;
                }
            }
        }
    }
    assert_eq!(p.external_bytes, lengths.iter().sum::<usize>() as u64);
    assert_eq!(p.odd_ranges, odd);
    assert_eq!(p.bucket_bytes, bins);
    assert_eq!(p.slot_bytes, slots);
    assert_eq!(
        p.peak_link_bytes,
        pairs.into_iter().flatten().max().unwrap()
    );
}

#[test]
fn placement_and_slot_witnesses_publish_together_or_not_at_all() {
    if let Some(path) = std::env::var_os("QDB_PLACEMENT_CRASH") {
        let root = Path::new(&path);
        let initial = std::env::var_os("QDB_INITIAL").is_some();
        let mut db = if initial {
            bind(root, CodePlacement::Balanced)
        } else {
            open(root, TierReadMode::Frame).unwrap()
        };
        let point = std::env::var("QDB_PLACE_POINT")
            .unwrap()
            .parse::<u8>()
            .unwrap();
        if point <= 4 {
            crate::tier::arm_pool(point as usize);
        } else {
            ABORT.set(point - 4);
        }
        transfer(&db).install(&mut db).unwrap();
        panic!("missed placement crash point");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for point_id in 1..=7 {
            let (dir, first) = setup(recovery);
            let root = dir.path();
            let initial = point_id % 2 == 1;
            let mut db = bind(root, CodePlacement::Balanced);
            let mut lengths = Vec::new();
            if !initial {
                transfer(&db).install(&mut db).unwrap();
                lengths.push(first.len());
            }
            let read = db.db.begin_read().unwrap();
            let end = if initial { 2 } else { 4 };
            let n = read
                .open_table(PACKS)
                .unwrap()
                .get(end)
                .unwrap()
                .unwrap()
                .value()
                .len();
            drop((read, db));
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            if initial {
                cmd.env("QDB_INITIAL", "1");
            }
            let child=cmd.args(["--exact","partition::external::tests::code::placement::placement_and_slot_witnesses_publish_together_or_not_at_all"])
                .env("QDB_PLACEMENT_CRASH",root).env("QDB_PLACE_POINT",point_id.to_string()).output().unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let mut db = open(root, TierReadMode::Frame).unwrap();
            if point_id == 7 {
                lengths.push(n);
            }
            if lengths.is_empty() {
                assert_eq!(db.code_placement().unwrap().mode, CodePlacement::Digest);
                db = db.with_code_placement(CodePlacement::Balanced).unwrap();
            }
            assert_layout(
                db.code_placement().unwrap(),
                CodePlacement::Balanced,
                &lengths,
            );
            assert_eq!(db.frame_index().unwrap().through, 2 * lengths.len() as u64);
            if point_id != 7 {
                transfer(&db).install(&mut db).unwrap();
                assert_eq!(db.tier_code().unwrap().reused, point_id.min(4));
                lengths.push(n);
            }
            assert_layout(
                db.code_placement().unwrap(),
                CodePlacement::Balanced,
                &lengths,
            );
            assert_eq!(point(&db, 2).unwrap(), "original 2");
            assert_eq!(db.commit(&row(4)).unwrap().sequence, 4);
        }
    }
}

#[test]
fn backfill_preserves_buckets_and_no_sibling_or_other_layout_supplies_a_read() {
    for mode in [CodePlacement::Cycle, CodePlacement::Balanced] {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = open(root, TierReadMode::Auto)
            .unwrap()
            .with_code_placement(mode)
            .unwrap();
        let prepared = transfer(&db);
        let loc = prepared.staged.locator;
        let slots = loc.code_slots();
        let files = slots.map(|i| slot(root, i).join(loc.code_name()));
        assert!(slots.iter().all(|i| i % 2 == 0));
        let stale = transfer(&db);
        prepared.install(&mut db).unwrap();
        assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
        let state = db.code_placement().unwrap();
        assert_layout(state, mode, &[raw.len()]);
        for _ in 0..2 {
            assert_eq!(point(&db, 2).unwrap(), "original 2");
        }
        assert_eq!(db.tier_cache().unwrap().hits, 1);
        let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
        let old = db.db.begin_read().unwrap();
        let earlier = Frames::open(&old, db.tier.as_ref()).unwrap();
        Backfill::prepare(&db)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
        assert_eq!(db.code_placement().unwrap(), state);
        assert_eq!(db.frame_index().unwrap().through, 2);
        let fresh = db.db.begin_read().unwrap();
        let new = Frames::open(&fresh, db.tier.as_ref()).unwrap();
        assert_eq!(
            earlier.sparse(2).unwrap().value(),
            new.sparse(2).unwrap().value()
        );
        drop((old, earlier, fresh, new, db));
        assert!(Store::open_pool(root.join("db"), Default::default(), &root.join("code")).is_err());
        assert!(
            bind(root, mode)
                .with_code_placement(CodePlacement::Digest)
                .is_err()
        );
        let db = open(root, TierReadMode::Frame).unwrap();
        let shards = files.each_ref().map(|f| fs::read(f).unwrap());
        for (i, &s) in slots.iter().enumerate() {
            fs::write(slot(root, s ^ 1).join(loc.code_name()), &shards[i]).unwrap();
        }
        for i in 0..3 {
            for j in i + 1..4 {
                fs::remove_file(&files[i]).unwrap();
                fs::remove_file(&files[j]).unwrap();
                assert_eq!(point(&db, 1).unwrap(), "original 1");
                assert_eq!(db.code_placement().unwrap(), state);
                for k in [i, j] {
                    fs::write(&files[k], &shards[k]).unwrap();
                }
            }
        }
        for f in &files[..3] {
            fs::remove_file(f).unwrap();
        }
        assert!(matches!(
            point(&db, 2),
            Err(Error::Corrupt("no verified coded pair"))
        ));
        drop(db);
        let source = root.join("tier");
        let object = format!("{}.qpk", &loc.code_name()[..64]);
        fs::write(source.join(object), &raw).unwrap();
        let restored = recover(
            root,
            CodeRepairOptions {
                source_dir: Some(&source),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(restored.source_read_bytes, raw.len() as u64);
        let db = open(root, TierReadMode::Frame).unwrap();
        assert_eq!(point(&db, 1).unwrap(), "original 1");
        assert_eq!(db.code_placement().unwrap(), state);
    }
}

#[test]
fn corrupt_or_foreign_placement_cannot_select_another_copy() {
    for kind in 0..5 {
        let (dir, _) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = bind(root, CodePlacement::Cycle);
        transfer(&db).install(&mut db).unwrap();
        transfer(&db).install(&mut db).unwrap();
        let write = db.begin_write().unwrap();
        if kind < 3 {
            let mut packs = write.open_table(PACKS).unwrap();
            let mut raw = packs.get(4).unwrap().unwrap().value().to_vec();
            match kind {
                0 => raw[4] = 2,
                1 => raw[2] = b'B',
                _ => {
                    raw[2] = b'L';
                    raw[4] = 0;
                }
            }
            let checksum = Sha256::digest(&raw[..44]);
            raw[44..76].copy_from_slice(&checksum);
            packs.insert(4, raw.as_slice()).unwrap();
        } else {
            let mut meta = write.open_table(METADATA).unwrap();
            let mut bytes = meta.get(LAYOUT_KEY).unwrap().unwrap().value().to_vec();
            bytes[11] ^= 1;
            if kind == 4 {
                let at = bytes.len() - 32;
                let (body, checksum) = bytes.split_at_mut(at);
                checksum.copy_from_slice(&Sha256::digest(body));
            }
            meta.insert(LAYOUT_KEY, bytes.as_slice()).unwrap();
        }
        write.commit().unwrap();
        drop(db);
        assert!(matches!(
            open(root, TierReadMode::Frame),
            Err(Error::Corrupt(_))
        ));
    }
}

#[test]
fn a_full_audit_reconstructs_the_distribution_not_just_its_sum() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = bind(dir.path(), CodePlacement::Cycle);
    for n in 6..=12 {
        db.commit(&row(n)).unwrap();
    }
    for _ in 0..8 {
        Batch::prepare(&db, 1, 0)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    while let Some(t) = Transfer::prepare(&db).unwrap() {
        t.install(&mut db).unwrap();
    }
    let pin = db.pin(None).unwrap();
    let before = db.code_placement().unwrap();
    assert_eq!(before.external_ranges, 10);
    assert_eq!(
        db.audit_page(pin, 0, Default::default())
            .unwrap()
            .transactions,
        12
    );
    let tx = db.begin_write().unwrap();
    {
        let mut meta = tx.open_table(METADATA).unwrap();
        let mut raw = meta.get(LAYOUT_KEY).unwrap().unwrap().value().to_vec();
        raw[12..20].copy_from_slice(&(before.bucket_bytes[0] - 1).to_be_bytes());
        raw[28..36].copy_from_slice(&(before.bucket_bytes[2] + 1).to_be_bytes());
        let end = raw.len() - 32;
        let (covered, checksum) = raw.split_at_mut(end);
        checksum.copy_from_slice(&Sha256::digest(covered));
        meta.insert(LAYOUT_KEY, raw.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    assert_eq!(
        db.code_placement().unwrap().external_bytes,
        before.external_bytes
    );
    assert!(matches!(
        db.audit_page(pin, 0, Default::default()),
        Err(Error::Corrupt("coded placement audit totals disagree"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}
