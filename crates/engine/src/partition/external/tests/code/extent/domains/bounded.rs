use super::*;
use crate::tier::domains::directory::{ROOT_BYTES, TABLE};
mod cells;
mod flow;
mod packed;

fn enroll(path: &Path, n: usize) -> String {
    let mut db = bind(path, n).unwrap();
    let result = db.enroll().unwrap();
    assert_eq!(result.root_bytes, ROOT_BYTES as u64);
    assert_eq!(result.proof_bytes, db.layout().record_bytes);
    assert_eq!(result.checked_bytes, db.layout().coded_bytes);
    assert_eq!(result.witness_bytes, 80 + 32 * result.layout.files);
    assert_eq!(result.route_bytes, 2 * (96 + 40 + 36 + 32));
    assert_eq!(result.table_keys_bytes, 40);
    assert!(db.enroll().is_err());
    result.generation
}

fn indexed(path: &Path, n: usize, key: &str) -> Result<DomainStore> {
    DomainStore::open_indexed(&path.join("db"), &path.join("domains"), n, key)
}

fn damage_record(root: &Path, key: u64, position: usize) {
    let db = open(root, TierReadMode::Frame).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut table = tx.open_table(TABLE).unwrap();
        let mut bytes = table.get(key).unwrap().unwrap().value().to_vec();
        bytes[position] ^= 0xff;
        table.insert(key, bytes.as_slice()).unwrap();
    }
    tx.commit().unwrap();
}

#[test]
fn bounded_binds_load_only_boundary_routes_and_keep_all_surviving_bases() {
    for n in 4..=6 {
        let dir = setup_domain(RecoveryMode::Scan, n);
        let root = dir.path();
        let token = enroll(root, n);
        let replay = bind(root, n).unwrap().map_bytes();
        for missing in 0..n {
            hide(root, missing, false);
            for other in missing + 1..n {
                hide(root, other, false);
                let db = indexed(root, n, &token).unwrap();
                assert!(db.map_bytes() < replay);
                let cost = db.directory_io().unwrap();
                assert_eq!(cost.root_bytes, 173);
                assert_eq!(cost.route_reads, if n == 4 { 0 } else { 2 });
                assert_eq!(cost.route_bytes, cost.route_reads * 204);
                assert_eq!(cost.witness_bytes, 0);
                for seq in 1..=18 {
                    assert_eq!(point(db.reader(), seq).unwrap(), format!("original {seq}"));
                }
                let after = db.directory_io().unwrap();
                assert_eq!(
                    after.route_reads - cost.route_reads,
                    if n == 4 { 0 } else { 18 }
                );
                assert_eq!(after.witness_reads, 0);
                drop(db);
                hide(root, other, true);
            }
            hide(root, missing, true);
        }
    }
}

#[test]
fn continuation_rehashes_each_earlier_target_and_never_its_donors() {
    for n in 4..=6 {
        let dir = setup_domain(RecoveryMode::AllocatorSnapshot, n);
        let root = dir.path();
        let token = enroll(root, n);
        hide(root, 2, false);
        clear(root, 1);
        let first = indexed(root, n, &token)
            .unwrap()
            .repairer()
            .repair(1, 2, 0, 1)
            .unwrap();
        assert_eq!(first.next, Some(10));
        let mut db = indexed(root, n, &token).unwrap();
        for after in [0, 1, 4, 9, 19, u64::MAX] {
            assert!(matches!(
                db.repairer().resume(1, 2, after),
                Err(Error::Invalid(_))
            ));
        }
        let before = db.reader().pin(None).unwrap();
        let job = db.repairer();
        let worker = std::thread::spawn(move || job.resume(1, 2, 10).unwrap());
        let ack = db.commit(&row(19)).unwrap();
        let proof = worker.join().unwrap();
        let rest = proof.suffix.unwrap();
        assert_eq!(
            first.written_bytes + rest.written_bytes,
            db.layout().group_bytes
        );
        assert_eq!(
            first.donor_bytes + rest.donor_bytes,
            db.layout().group_bytes * (n - 2) as u64
        );
        assert_eq!(proof.prefix.read_bytes, first.written_bytes);
        assert_eq!(proof.prefix.files, first.created);
        assert_eq!(proof.prefix.extents, 1);
        assert_eq!((proof.verified_through, proof.verified_ranges), (18, 16));
        assert_eq!(
            db.reader()
                .audit_page(before, 0, Default::default())
                .unwrap()
                .transactions,
            18
        );
        let complete = db.repairer().resume(1, 2, 18).unwrap();
        assert!(complete.suffix.is_none());
        assert_eq!(complete.prefix.read_bytes, db.layout().group_bytes);
        drop(db);
        hide(root, 2, true);
        let mut db = indexed(root, n, &token).unwrap();
        assert_eq!(ack, db.commit(&row(19)).unwrap());
        let back = db.repairer().check_group(2, 0, 2).unwrap();
        assert_eq!(back.target_read_bytes, db.layout().group_bytes);
        assert_eq!(back.written_bytes, 0);
    }
}

#[test]
fn a_valid_hint_cannot_hide_deterioration_or_an_absent_file() {
    for absent in [false, true] {
        let dir = setup_domain(RecoveryMode::Scan, 6);
        let root = dir.path();
        let token = enroll(root, 6);
        hide(root, 0, false);
        clear(root, 5);
        let db = indexed(root, 6, &token).unwrap();
        db.repairer().repair(5, 0, 0, 1).unwrap();
        let path = (10..12)
            .flat_map(|s| fs::read_dir(slot_of(root, s)).unwrap())
            .next()
            .unwrap()
            .unwrap()
            .path();
        if absent {
            fs::remove_file(&path).unwrap();
        } else {
            damage(&path);
        }
        assert!(matches!(
            db.repairer().resume(5, 0, 10),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
        drop(db);
        let recovered = indexed(root, 6, &token).unwrap();
        let bill = recovered.repairer().repair(5, 0, 0, 2).unwrap();
        assert_eq!(bill.created + bill.repaired, 1);
        let proof = recovered.repairer().resume(5, 0, 18).unwrap();
        assert_eq!(proof.verified_ranges, 16);
    }
}

#[test]
fn revocation_does_not_reauthorize_a_stale_or_foreign_binding() {
    let dir = setup_domain(RecoveryMode::Scan, 6);
    let other = setup_domain(RecoveryMode::Scan, 6);
    let root = dir.path();
    let db = root.join("db");
    let first = enroll(root, 6);
    let foreign = enroll(other.path(), 6);
    assert!(indexed(root, 6, &foreign).is_err());
    assert!(indexed(root, 5, &first).is_err());
    assert!(DomainStore::revoke(&db, &foreign).is_err());
    let open = indexed(root, 6, &first).unwrap();
    assert!(DomainStore::revoke(&db, &first).is_err());
    drop(open);
    assert_eq!(
        DomainStore::generation(&db).unwrap().as_deref(),
        Some(first.as_str())
    );
    DomainStore::revoke(&db, &first).unwrap();
    assert_eq!(DomainStore::generation(&db).unwrap(), None);
    assert!(indexed(root, 6, &first).is_err());
    let second = enroll(root, 6);
    assert_ne!(first, second);
    assert!(indexed(root, 6, &first).is_err());
    assert!(indexed(root, 6, &second).is_ok());
}

#[test]
fn corrupt_persistent_routes_paths_witnesses_and_roots_fail_closed() {
    for (key, offset) in [(0, 8), (1, 70), (1, 180), (2, 18), (21, 152), (22, 1)] {
        let dir = setup_domain(RecoveryMode::Scan, 6);
        let root = dir.path();
        let token = enroll(root, 6);
        damage_record(root, key, offset);
        if matches!(key, 2 | 22) {
            let db = indexed(root, 6, &token).unwrap();
            assert!(matches!(
                db.repairer().resume(1, 3, 18),
                Err(Error::Corrupt(_))
            ));
        } else {
            assert!(matches!(indexed(root, 6, &token), Err(Error::Corrupt(_))));
        }
    }
}

#[test]
fn bounded_startup_does_not_touch_an_unselected_middle_route() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut store = seed_extents(root, 65, 4, CodePlacement::Window);
    for _ in 0..17 {
        stage(&store).install(&mut store).unwrap();
    }
    drop(store);
    DomainStore::build(
        &root.join("db"),
        &root.join("code"),
        &root.join("domains"),
        6,
    )
    .unwrap();
    let mut full = bind(root, 6).unwrap();
    let e = full.enroll().unwrap();
    let bytes = full.map_bytes();
    drop(full);
    // The ninth extent begins after position 34, away from both startup reads.
    damage_record(root, 2 * 34 + 1, 76);
    let db = indexed(root, 6, &e.generation).unwrap();
    assert!(db.map_bytes() < bytes / 4);
    let bill = db.directory_io().unwrap();
    assert_eq!(bill.route_reads, 2);
    assert_eq!(bill.route_bytes, 2 * (96 + 36 + 5 * 32) + 5 * (4 + 1));
    assert_eq!(point(db.reader(), 3).unwrap(), "original 3");
    assert_eq!(point(db.reader(), 67).unwrap(), "original 67");
    assert!(matches!(point(db.reader(), 35), Err(Error::Corrupt(_))));
    assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
}

#[test]
fn locally_rehashed_witness_still_needs_the_original_commitment() {
    let dir = setup_domain(RecoveryMode::Scan, 6);
    let root = dir.path();
    let token = enroll(root, 6);
    let db = open(root, TierReadMode::Frame).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut table = tx.open_table(TABLE).unwrap();
        let seed = Sha256::digest(&table.get(0).unwrap().unwrap().value()[..109]);
        let route = table.get(1).unwrap().unwrap().value().to_vec();
        let mut witness = table.get(2).unwrap().unwrap().value().to_vec();
        let end = witness.len() - 32;
        witness[8] ^= 1;
        let mut hash = Sha256::new();
        hash.update(b"QoreDB/witness/v1");
        hash.update(seed);
        hash.update(0u64.to_be_bytes());
        hash.update(&route[104..136]);
        hash.update(&witness[..end]);
        witness[end..].copy_from_slice(&hash.finalize());
        table.insert(2, witness.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    let db = indexed(root, 6, &token).unwrap();
    // Even an unrelated slot cannot accept a forged witness set.
    assert!(matches!(
        db.repairer().resume(5, 2, 18),
        Err(Error::Corrupt(
            "slot commitments differ from authorized root"
        ))
    ));
}

#[test]
fn enrollment_rejects_a_bad_role_even_with_enough_good_inputs_for_reads() {
    let dir = setup_domain(RecoveryMode::Scan, 6);
    let root = dir.path();
    let mut db = bind(root, 6).unwrap();
    let file = fs::read_dir(slot_of(root, 0))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    damage(&file);
    assert!(matches!(db.enroll(), Err(Error::Corrupt(_))));
    drop(db);
    assert!(DomainStore::generation(&root.join("db")).unwrap().is_none());
}

#[test]
fn a_new_sealed_extent_invalidates_the_old_binding_without_losing_the_tail() {
    let dir = setup_domain(RecoveryMode::Scan, 6);
    let root = dir.path();
    let token = enroll(root, 6);
    let mut ordinary = open(root, TierReadMode::Frame).unwrap();
    let ack = ordinary.commit(&row(19)).unwrap();
    Batch::prepare(&ordinary, 1, 0)
        .unwrap()
        .unwrap()
        .install(&mut ordinary)
        .unwrap();
    stage(&ordinary).install(&mut ordinary).unwrap();
    drop(ordinary);
    assert!(matches!(
        indexed(root, 6, &token),
        Err(Error::Corrupt("domain directory binding mismatch"))
    ));
    DomainStore::revoke(&root.join("db"), &token).unwrap();
    let mut current = open(root, TierReadMode::Frame).unwrap();
    assert_eq!(current.commit(&row(19)).unwrap(), ack);
    assert_eq!(point(&current, 19).unwrap(), "original 19");
    assert_eq!(current.code_extents().unwrap().external_ranges, 17);
}

#[test]
fn a_second_crash_during_the_suffix_gives_no_prefix_credit() {
    if let Some(path) = std::env::var_os("QDB_RESUME_ROOT") {
        let token = std::env::var("QDB_RESUME_TOKEN").unwrap();
        let db = indexed(Path::new(&path), 6, &token).unwrap();
        crate::tier::arm_mirror(std::env::var("QDB_RESUME_STEP").unwrap().parse().unwrap());
        db.repairer().resume(1, 2, 10).unwrap();
        panic!("missed suffix crash");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for step in 1..=3 {
            let dir = setup_domain(mode, 6);
            let root = dir.path();
            let token = enroll(root, 6);
            hide(root, 2, false);
            clear(root, 1);
            let first = indexed(root, 6, &token)
                .unwrap()
                .repairer()
                .repair(1, 2, 0, 1)
                .unwrap();
            let name = concat!(
                module_path!(),
                "::a_second_crash_during_the_suffix_gives_no_prefix_credit"
            );
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name.split_once("::").unwrap().1])
                .env("QDB_RESUME_ROOT", root)
                .env("QDB_RESUME_TOKEN", &token)
                .env("QDB_RESUME_STEP", step.to_string())
                .output()
                .unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let db = indexed(root, 6, &token).unwrap();
            let receipt = db.repairer().resume(1, 2, 10).unwrap();
            let suffix = receipt.suffix.unwrap();
            assert_eq!(receipt.prefix.read_bytes, first.written_bytes);
            assert_eq!(
                receipt.prefix.read_bytes + suffix.target_read_bytes + suffix.readback_bytes,
                db.layout().group_bytes
            );
            assert_eq!(
                first.donor_bytes + suffix.donor_bytes,
                4 * db.layout().group_bytes
            );
            assert_eq!(db.directory_io().unwrap().witness_reads, 1);
            assert_eq!(receipt.verified_ranges, 16);
        }
    }
}

#[test]
fn activation_and_revocation_are_atomic_at_both_commit_boundaries() {
    if let Some(root) = std::env::var_os("QDB_DIRECTORY_FAULT") {
        let root = Path::new(&root);
        let stage = std::env::var("QDB_DIRECTORY_STAGE")
            .unwrap()
            .parse()
            .unwrap();
        crate::partition::domains::bounded::arm(stage);
        if stage <= 2 {
            bind(root, 6).unwrap().enroll().unwrap();
        } else {
            DomainStore::revoke(
                &root.join("db"),
                &std::env::var("QDB_DIRECTORY_ID").unwrap(),
            )
            .unwrap();
        }
        panic!("missing crash boundary");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for stage in 1..=4 {
            let dir = setup_domain(mode, 6);
            let root = dir.path();
            let id = if stage > 2 {
                enroll(root, 6)
            } else {
                String::new()
            };
            let test = concat!(
                module_path!(),
                "::activation_and_revocation_are_atomic_at_both_commit_boundaries"
            );
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test.split_once("::").unwrap().1])
                .env("QDB_DIRECTORY_ID", &id)
                .env("QDB_DIRECTORY_FAULT", root)
                .env("QDB_DIRECTORY_STAGE", stage.to_string())
                .output()
                .unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let seen = DomainStore::generation(&root.join("db")).unwrap();
            assert_eq!(seen.is_some(), matches!(stage, 2 | 3));
            if let Some(key) = seen {
                if stage == 3 {
                    assert_eq!(key, id);
                }
                let db = indexed(root, 6, &key).unwrap();
                assert_eq!(db.repairer().resume(2, 3, 18).unwrap().verified_ranges, 16);
            } else {
                assert!(indexed(root, 6, &id).is_err());
            }
            assert_eq!(
                point(&open(root, TierReadMode::Frame).unwrap(), 13).unwrap(),
                "original 13"
            );
        }
    }
}
