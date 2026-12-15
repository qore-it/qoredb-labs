use super::*;
use std::io::ErrorKind;

#[test]
fn maintenance_options_default_to_off_and_are_bounded() {
    let options = MaintenanceOptions::default();
    assert_eq!(options.mode, MaintenanceMode::Off);
    assert!((1..=16).contains(&options.rows), "rows={}", options.rows);
    assert!(
        (1..=60000).contains(&options.interval_ms),
        "interval_ms={}",
        options.interval_ms
    );
    let copied = options;
    assert_eq!(copied.rows, options.rows);
    assert_eq!(copied.interval_ms, options.interval_ms);

    for (rows, interval_ms) in [(0, 1), (17, 1), (16, 0), (16, 60_001)] {
        let error = invalid_bind(rows, interval_ms);
        assert_eq!(
            error.kind(),
            ErrorKind::InvalidInput,
            "rows={rows} interval_ms={interval_ms}"
        );
    }
}

#[test]
fn off_controls_and_legacy_binds_never_start_background_indexing() {
    enum Build {
        Managed,
        Bind,
        Grouped,
    }
    for build in [Build::Managed, Build::Bind, Build::Grouped] {
        let dir = temp();
        let root = dir.path().join("data");
        seed(&root, 16, &[3, 9]);
        let socket = dir.path().join("db.sock");
        let mut server = match build {
            Build::Managed => Running::managed(&root, &socket, MaintenanceMode::Off, 16, 1, 1),
            Build::Bind => Running::legacy(&root, &socket, false),
            Build::Grouped => Running::legacy(&root, &socket, true),
        };
        let mut client = server.client();
        let cut = client.pin("main", None).unwrap();
        for _ in 0..3 {
            assert_eq!(first_page(&mut client, &cut).path, SearchPath::Scan);
        }
        let status = client.maintenance().unwrap();
        assert_eq!(status.options.mode, MaintenanceMode::Off);
        assert_eq!(status.selective_scans, 0);
        assert_eq!(status.head, 16);
        assert_no_index(&status);
        server.stop();
    }
}

#[test]
fn off_mode_still_maintains_a_complete_index_on_main_commit() {
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 8, &[2, 5]);
    let mut store = Store::open(&root, StoreOptions::default()).unwrap();
    let progress = store.index_text(None).unwrap();
    assert!(progress.complete);
    drop(store);

    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Off, 16, 1, 1);
    let mut client = server.client();
    let before = client.maintenance().unwrap();
    assert_eq!(before.options.mode, MaintenanceMode::Off);
    assert_eq!(before.head, 8);
    assert!(
        before
            .text
            .is_some_and(|text| text.complete && text.through == 8)
    );
    assert_eq!(before.text_batches, 0);

    let mutation = put("late/target", "target late", 100);
    let receipt = client.commit(&request("late".into(), mutation)).unwrap();
    assert_eq!(receipt.sequence, 9);
    let after = wait_for(&mut client, WAIT, |status| {
        status.head == 9
            && status
                .text
                .is_some_and(|text| text.complete && text.through == 9)
    });
    assert_eq!(after.text_batches, 0, "off mode ran a background batch");
    assert_batch_bounds(&after, 16);

    let cut = client.pin("main", None).unwrap();
    assert_same_answer(
        &mut client,
        &cut,
        "target",
        SearchSelector::One(Selector::Latest),
    );
    server.stop();
}

#[test]
fn an_empty_store_needs_no_maintenance_work() {
    let dir = temp();
    let root = dir.path().join("data");
    empty(&root);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Eager, 16, 1, 1);
    let mut client = server.client();
    // Eager may install an empty manifest; it must still perform no transaction work.
    let status = wait_for(&mut client, WAIT, |status| {
        !status.text_pending && !status.time_pending
    });
    assert_eq!(status.options.mode, MaintenanceMode::Eager);
    assert_eq!(status.head, 0);
    assert_eq!(status.text_transactions, 0);
    assert_eq!(status.time_transactions, 0);
    assert_eq!(status.max_batch_transactions, 0);
    assert_eq!(status.decoded_bytes, 0);
    assert_batch_bounds(&status, 16);
    let text = status.text.expect("eager empty manifest");
    let time = status.time.expect("new store time coverage");
    assert_eq!((text.through, time.through), (0, 0));
    assert!(text.complete && time.complete);
    client
        .commit(&request("initial".into(), put("first", "first", 12)))
        .unwrap();
    let current = client.maintenance().unwrap();
    assert_eq!(current.text.unwrap().through, 1);
    assert_eq!(current.text_transactions, 0);
    let cut = client.pin("main", None).unwrap();
    assert_eq!(
        client
            .search(&cut, "first", &SearchOptions::default())
            .unwrap()
            .path,
        SearchPath::Index
    );
    server.stop();
}
