use super::cells::{lane, lose, toggle};
use super::*;
use crate::tier::domains::directory::book::ADDRESSES;
use crate::{CellPolicy, PackMode};

fn create(root: &Path, lanes: usize, mode: PackMode) -> (String, String) {
    let result = bind(root, 4).unwrap().enroll_packed().unwrap();
    let key = result.packed.unwrap();
    assert_eq!(key.header_bytes, 100);
    assert_eq!(key.key_bytes, 8 * (1 + result.layout.extents));
    assert_eq!(
        key.row_bytes,
        result.layout.extents
            * (120 + 32 * u64::from(result.layout.extents.next_power_of_two().ilog2()))
    );
    let db = indexed(root, 4, &result.generation).unwrap();
    let (cost, book, proofs) = db
        .pack_cells(&root.join("cells"), lanes, mode, &key.root)
        .unwrap();
    assert_eq!(proofs, result.proof_bytes);
    assert_eq!(book.reads, result.layout.extents);
    assert_eq!(book.row_bytes, key.row_bytes);
    assert_eq!(cost.source_bytes, result.layout.coded_bytes);
    assert_eq!(cost.written_bytes, cost.source_bytes);
    assert_eq!(cost.readback_bytes, cost.source_bytes);
    (result.generation, key.root)
}

fn attach(
    root: &Path,
    keys: &(String, String),
    lanes: usize,
    mode: PackMode,
) -> Result<DomainStore> {
    DomainStore::open_packed(
        &root.join("db"),
        &root.join("cells"),
        &keys.0,
        &keys.1,
        lanes,
        mode,
    )
}

fn long() -> tempfile::TempDir {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut store = seed_extents(root, 65, 2, CodePlacement::Window);
    for _ in 0..33 {
        stage(&store).install(&mut store).unwrap();
    }
    drop(store);
    DomainStore::build(
        &root.join("db"),
        &root.join("code"),
        &root.join("domains"),
        4,
    )
    .unwrap();
    dir
}

#[test]
fn both_layouts_keep_original_history_and_rebuild_the_exact_lost_symbols() {
    for (mode, n) in [
        (PackMode::Stripe, 1),
        (PackMode::Stripe, 4),
        (PackMode::Range, 4),
        (PackMode::Range, 8),
    ] {
        let dir = setup_domain(RecoveryMode::Scan, 4);
        let root = dir.path();
        let keys = create(root, n, mode);
        let wrong = if mode == PackMode::Range {
            PackMode::Stripe
        } else {
            PackMode::Range
        };
        assert!(attach(root, &keys, n, wrong).is_err());
        assert!(
            DomainStore::open_cells(&root.join("db"), &root.join("cells"), &keys.0, n).is_err()
        );
        let db = attach(root, &keys, n, mode).unwrap();
        assert_eq!(db.pack_io().unwrap().reads, 2);
        for i in 1..=18 {
            assert_eq!(point(db.reader(), i).unwrap(), format!("original {i}"));
        }
        assert_eq!(db.pack_io().unwrap().reads, 20);
        drop(db);
        for t in 0..4 {
            let h = (t + 1) % 4;
            toggle(root, h, false);
            let missing = lose(root, t, 1 | (1 << (n - 1)), n);
            let volume = missing.iter().map(|p| p.1.len() as u64).sum::<u64>();
            let db = attach(root, &keys, n, mode).unwrap();
            for i in 1..=18 {
                assert_eq!(point(db.reader(), i).unwrap(), format!("original {i}"));
            }
            let job = db.repairer();
            let short = CellPolicy {
                extents: 1,
                ..Default::default()
            };
            assert!(matches!(
                job.recover_cells(t, short),
                Err(Error::Invalid(_))
            ));
            assert!(missing.iter().all(|p| !p.0.exists()));
            let r = job.recover_cells(t, Default::default()).unwrap().work;
            assert!(r.complete);
            assert_eq!(r.donor_bytes, 2 * volume);
            assert_eq!(r.written_bytes, volume);
            assert_eq!(r.target_read_bytes + volume, db.layout().group_bytes);
            assert_eq!(r.max_unit_bytes, db.layout().group_bytes);
            for (file, bytes) in missing {
                assert_eq!(fs::read(file).unwrap(), bytes);
            }
            drop(job);
            drop(db);
            toggle(root, h, true);
            let back = attach(root, &keys, n, mode)
                .unwrap()
                .repairer()
                .check_group(h, 0, 2)
                .unwrap();
            assert_eq!(back.donor_bytes, back.target_read_bytes);
            assert_eq!(back.written_bytes, 0);
        }
    }
}

#[test]
fn a_second_container_can_be_interrupted_and_resumed_without_prefix_credit() {
    let dir = long();
    let root = dir.path();
    let keys = create(root, 4, PackMode::Range);
    toggle(root, 2, false);
    let gone = lose(root, 3, 3, 4);
    let db = attach(root, &keys, 4, PackMode::Range).unwrap();
    let first = db
        .repairer()
        .recover_cells(
            3,
            CellPolicy {
                extents: 32,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!first.work.complete);
    assert_eq!(
        (first.work.extents, first.work.ranges, first.work.through),
        (32, 64, 66)
    );
    drop(db);
    let mut db = attach(root, &keys, 4, PackMode::Range).unwrap();
    let worker = db.repairer();
    let pending =
        std::thread::spawn(move || worker.recover_cells(3, Default::default()).unwrap().work);
    let ack = db.commit(&row(68)).unwrap();
    let last = pending.join().unwrap();
    assert!(last.complete);
    assert_eq!((last.ranges, last.extents), (65, 33));
    assert_eq!(
        last.target_read_bytes + last.written_bytes,
        db.layout().group_bytes
    );
    assert_eq!(last.created + first.work.created, gone.len() as u64);
    for (file, bytes) in gone {
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
    drop(db);
    let mut db = attach(root, &keys, 4, PackMode::Range).unwrap();
    assert_eq!(ack, db.commit(&row(68)).unwrap());
    assert_eq!(point(db.reader(), 68).unwrap(), "original 68");
}

#[test]
fn packed_sources_and_both_catalog_roots_are_required() {
    let dir = setup_domain(RecoveryMode::Scan, 4);
    let root = dir.path();
    let keys = create(root, 4, PackMode::Range);
    let catalog = root.join("db");
    assert_eq!(
        DomainStore::pack_generation(&catalog).unwrap().unwrap(),
        format!("{}:{}", keys.0, keys.1)
    );
    assert!(attach(root, &(keys.0.clone(), "0".repeat(64)), 4, PackMode::Range).is_err());
    assert!(attach(root, &keys, 8, PackMode::Range).is_err());
    let source = indexed(root, 4, &keys.0).unwrap();
    let file = fs::read_dir(slot_of(root, 0))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    damage(&file);
    let output = root.join("other");
    assert!(
        source
            .pack_cells(&output, 4, PackMode::Range, &keys.1)
            .is_err()
    );
    assert!(!output.exists());
    drop(source);
    DomainStore::revoke(&catalog, &keys.0).unwrap();
    assert_eq!(DomainStore::pack_generation(&catalog).unwrap(), None);
    assert!(attach(root, &keys, 4, PackMode::Range).is_err());
}

#[test]
fn a_bad_middle_address_is_not_read_until_used_and_cannot_steer_repair() {
    let dir = long();
    let root = dir.path();
    let keys = create(root, 4, PackMode::Range);
    let db = open(root, TierReadMode::Frame).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut table = tx.open_table(ADDRESSES).unwrap();
        let mut bad = table.get(35).unwrap().unwrap().value().to_vec();
        bad[22] ^= 1;
        table.insert(35, bad.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    let db = attach(root, &keys, 4, PackMode::Range).unwrap();
    assert_eq!(db.pack_io().unwrap().reads, 2);
    assert_eq!(point(db.reader(), 67).unwrap(), "original 67");
    assert!(matches!(point(db.reader(), 35), Err(Error::Corrupt(_))));
    assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    drop(db);
    let lost = lose(root, 1, 1, 4);
    let db = attach(root, &keys, 4, PackMode::Range).unwrap();
    assert!(matches!(
        db.repairer().recover_cells(1, Default::default()),
        Err(Error::Corrupt(_))
    ));
    assert!(lost.iter().all(|v| !v.0.exists()));
}

#[test]
fn same_length_patch_verifies_the_whole_container_and_replaces_only_bad_parts() {
    let dir = setup_domain(RecoveryMode::AllocatorSnapshot, 4);
    let root = dir.path();
    let keys = create(root, 4, PackMode::Range);
    let path = fs::read_dir(lane(root, 4, 0))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let original = fs::read(&path).unwrap();
    let mut bad = original.clone();
    bad[0] ^= 3;
    bad[4] ^= 2;
    fs::write(&path, &bad).unwrap();
    let db = attach(root, &keys, 4, PackMode::Range).unwrap();
    let r = db
        .repairer()
        .patch_packed(2, Default::default())
        .unwrap()
        .work;
    let patch = r.reflink.unwrap();
    assert_eq!(patch.cloned_files + patch.fallback_files, 1);
    assert_eq!(r.repaired, 1);
    assert_eq!(r.readback_bytes, original.len() as u64);
    assert_eq!(
        r.written_bytes,
        if patch.cloned_files == 1 {
            5
        } else {
            r.readback_bytes
        }
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(
        db.repairer()
            .recover_cells(2, Default::default())
            .unwrap()
            .work
            .donor_bytes,
        0
    );
}

#[test]
fn interrupted_container_publish_rechecks_all_members_before_credit() {
    if let Some(path) = std::env::var_os("QDB_PACK_CRASH") {
        let root = Path::new(&path);
        let stage = std::env::var("QDB_PACK_STEP")
            .unwrap()
            .parse::<u8>()
            .unwrap();
        let key = std::env::var("QDB_PACK_KEY").unwrap();
        match stage {
            1..=2 => {
                crate::partition::domains::bounded::arm(stage);
                bind(root, 4).unwrap().enroll_packed().unwrap();
            }
            3..=4 => {
                crate::partition::domains::bounded::arm(stage);
                DomainStore::revoke(&root.join("db"), &key).unwrap();
            }
            _ => {
                let pack = std::env::var("QDB_PACK_ROOT").unwrap();
                let db = attach(root, &(key, pack), 4, PackMode::Range).unwrap();
                crate::tier::arm_mirror(stage - 4);
                db.repairer().patch_packed(2, Default::default()).unwrap();
            }
        }
        panic!("missed pack fault");
    }
    for mode in [RecoveryMode::AllocatorSnapshot, RecoveryMode::Scan] {
        for stage in 1..=7 {
            let dir = setup_domain(mode, 4);
            let root = dir.path();
            let keys = if stage > 2 {
                create(root, 4, PackMode::Range)
            } else {
                (String::new(), String::new())
            };
            let corrupted = (stage > 4).then(|| {
                let file = fs::read_dir(lane(root, 4, 1))
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                let original = fs::read(&file).unwrap();
                damage(&file);
                (file, original)
            });
            let test = concat!(
                module_path!(),
                "::interrupted_container_publish_rechecks_all_members_before_credit"
            );
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test.split_once("::").unwrap().1])
                .env("QDB_PACK_CRASH", root)
                .env("QDB_PACK_STEP", stage.to_string())
                .env("QDB_PACK_KEY", &keys.0)
                .env("QDB_PACK_ROOT", &keys.1)
                .output()
                .unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let catalog = root.join("db");
            let token = DomainStore::pack_generation(&catalog).unwrap();
            let base = DomainStore::generation(&catalog).unwrap();
            assert_eq!(token.is_some(), !matches!(stage, 1 | 4));
            assert_eq!(token.is_some(), base.is_some());
            if let Some((path, bytes)) = corrupted {
                let db = attach(root, &keys, 4, PackMode::Range).unwrap();
                let fresh = db.repairer().patch_packed(2, Default::default()).unwrap();
                assert!(fresh.work.complete);
                assert_eq!(fresh.work.target_read_bytes, db.layout().group_bytes);
                assert_eq!(fs::read(path).unwrap(), bytes);
                assert_eq!(point(db.reader(), 17).unwrap(), "original 17");
            } else if let Some(pair) = token {
                let (generation, key) = pair.split_once(':').unwrap();
                assert_eq!(Some(generation), base.as_deref());
                indexed(root, 4, generation)
                    .unwrap()
                    .pack_cells(&root.join("retry"), 4, PackMode::Stripe, key)
                    .unwrap();
            }
        }
    }
}
