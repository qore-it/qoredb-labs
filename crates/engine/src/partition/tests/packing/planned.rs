use super::*;

fn prepare(db: &Store, mode: FramePacking, hits: &[u64]) -> Batch {
    Batch::prepare_observed(db, 6, 0, true, mode, hits)
        .unwrap()
        .unwrap()
}

#[test]
fn weighted_pairing_prepares_outside_the_writer_and_rejects_a_stale_plan() {
    let (dir, mut db) = setup();
    let control = prepare(&db, FramePacking::Independent, &[]);
    let greedy = prepare(&db, FramePacking::Temporal, &[]);
    let best = prepare(&db, FramePacking::Planned, &[3; 200]);
    let hits: Vec<_> = [3, 4, 7, 100].into_iter().cycle().take(64).collect();
    let weighted = prepare(&db, FramePacking::Adaptive, &hits);
    assert_eq!(best.plan.candidate_reads, 0);
    assert_eq!(weighted.plan.candidates, 4);
    assert_eq!(weighted.plan.candidate_reads, 32);
    assert_eq!(weighted.plan.selected_reads, 0);
    assert_eq!(weighted.plan.independent_bytes, control.moved_bytes());
    assert_eq!(
        weighted.plan.greedy_saved_bytes,
        control.moved_bytes() - greedy.moved_bytes()
    );
    assert_eq!(
        weighted.plan.optimal_saved_bytes,
        control.moved_bytes() - best.moved_bytes()
    );
    assert!(best.moved_bytes() <= greedy.moved_bytes());
    assert_eq!(
        (weighted.packing.temporal, weighted.packing.independent),
        (2, 4)
    );
    let pin = db.pin(None).unwrap();
    let snapshot = db.db.begin_read().unwrap();
    let old = Frames::open(&snapshot, None).unwrap();
    let page = db.feed(pin, 0, PageLimits::default()).unwrap();
    let saved = weighted.input_bytes - weighted.moved_bytes();
    db.commit(&request(9)).unwrap();
    let mut info = db.info().unwrap();
    info.stored_frame_bytes -= saved;
    weighted.install(&mut db).unwrap();
    assert_eq!(db.info().unwrap(), info);
    assert!(matches!(best.install(&mut db), Err(Error::Invalid(_))));
    let read = db.db.begin_read().unwrap();
    let table = read.open_table(PACKS).unwrap();
    let pack = table.get(6).unwrap().unwrap();
    let routes = marker(&read.open_table(METADATA).unwrap())
        .unwrap()
        .unwrap();
    let d = routes.directory(6, pack.value()).unwrap();
    for n in 1..=6 {
        let raw = &pack.value()[d.span(n).unwrap()];
        assert_eq!(raw[4], if n <= 4 { 3 } else { 4 });
        assert!(!frame::is_packed(old.get(n).unwrap().value()));
        if n > 4 {
            assert_eq!(raw[9..17], (n - 2).to_be_bytes());
        }
    }
    drop((snapshot, old, read, table, pack, db));
    let mut db = Store::open(dir.path().join("db"), Default::default()).unwrap();
    assert_eq!(
        frame::canonical(&db.feed(pin, 0, Default::default()).unwrap()).unwrap(),
        frame::canonical(&page).unwrap()
    );
    for n in 1..=9 {
        assert_eq!(db.commit(&request(n)).unwrap().sequence, n);
    }
}

#[test]
fn planning_does_not_cross_seals_or_mutation_boundaries() {
    let (_dir, mut db) = sample(0);
    let mut co = request(1);
    co.mutations.push(request(2).mutations[0].clone());
    db.commit(&co).unwrap();
    for n in 3..=5 {
        db.commit(&request(n)).unwrap();
    }
    let mut deleted = request(6);
    deleted.mutations[0].operation = Operation::Delete {
        reason: "removed".into(),
    };
    db.commit(&deleted).unwrap();
    let mut restored = request(8);
    restored.mutations[0].operation = Operation::Restore {
        payload: request(8).mutations[0].operation.payload().unwrap().into(),
    };
    db.commit(&restored).unwrap();
    let first = prepare(&db, FramePacking::Adaptive, &[4; 4096]);
    assert_eq!(first.plan.candidates, 1);
    assert_eq!(first.plan.selected_reads, 4096);
    assert_eq!(first.plan.penalty_units, first.plan.optimal_saved_bytes);
    first.install(&mut db).unwrap();
    db.commit(&request(7)).unwrap();
    db.commit(&request(10)).unwrap();
    let last = Batch::prepare_mode(&db, 2, 0, true, FramePacking::Planned)
        .unwrap()
        .unwrap();
    assert_eq!(last.plan.candidates, 0);
    last.install(&mut db).unwrap();
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, Default::default())
            .unwrap()
            .transactions,
        8
    );
}

#[test]
fn both_sides_of_plan_publication_recover_the_exact_prefix() {
    if let Some(root) = std::env::var_os("QDB_PLAN_CRASH") {
        let mut db = Store::open(root, Default::default()).unwrap();
        ABORT.set(Some(std::env::var("QDB_PLAN_AFTER").unwrap() == "true"));
        prepare(&db, FramePacking::Adaptive, &[3; 25])
            .install(&mut db)
            .unwrap();
        panic!("missed plan crash");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("db");
            let mut db = Store::create_with_recovery(&root, Default::default(), recovery).unwrap();
            for n in 1..=7 {
                db.commit(&request(n)).unwrap();
            }
            let batch = prepare(&db, FramePacking::Adaptive, &[3; 25]);
            let mut info = db.info().unwrap();
            if after {
                info.stored_frame_bytes -= batch.input_bytes - batch.moved_bytes();
            }
            let pin = db.pin(None).unwrap();
            let expected = db.feed(pin, 0, Default::default()).unwrap().items;
            drop(db);
            let proc=Command::new(std::env::current_exe().unwrap()).args(["--exact",
                "partition::tests::packing::planned::both_sides_of_plan_publication_recover_the_exact_prefix"])
                .env("QDB_PLAN_CRASH",&root).env("QDB_PLAN_AFTER",after.to_string()).output().unwrap();
            assert_eq!(proc.status.signal(), Some(6), "{proc:?}");
            let mut db = Store::open(root, Default::default()).unwrap();
            assert_eq!(db.info().unwrap(), info);
            assert_eq!(db.partitions().unwrap().through, if after { 6 } else { 0 });
            assert_eq!(db.feed(pin, 0, Default::default()).unwrap().items, expected);
            assert_eq!(db.commit(&request(5)).unwrap().sequence, 5);
        }
    }
}
