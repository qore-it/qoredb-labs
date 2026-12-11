use super::*;

#[test]
fn worker_retains_the_sidecar_even_if_its_name_is_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::create(temp.path(), "sidecar-test").unwrap();
    let plan = LoadPlan {
        horizon_ns: 1_000_000_000,
        interval_ns: 1_000_000_000,
        planned_offers: 1,
        planned_bytes: SYNC_LOAD_OP_BYTES,
        ..LoadPlan::for_window(16_000_000)
    };
    let (path, file, init) = prepare(&mut workspace, "sidecar.bin", plan).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"unowned replacement").unwrap();

    let report = writer_loop(
        path.clone(),
        file,
        plan,
        Instant::now(),
        init,
        StoreId([7; 16]),
        Arc::new(AtomicBool::new(false)),
    );
    assert_eq!(report.started, 1);
    assert!(report.failure.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"unowned replacement");
}
