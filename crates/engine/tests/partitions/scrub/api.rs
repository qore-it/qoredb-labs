//! Bind-time preconditions for the coded scrub and its disabled status.
use super::*;
use qoredb::service::ScrubPhase;

#[test]
fn the_scrub_needs_the_coded_tier_and_a_bounded_interval() {
    let dir = sample(SEALED);
    let root = dir.path();
    // Without the opt-in the prefix is reported as untouched.
    let mut server = serve(root, false, TierReadMode::Whole, None);
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    let off = c.code_scrub().unwrap();
    assert!(
        same_phase(&off.phase, &ScrubPhase::Disabled),
        "a server without the scrub reports {}",
        phase_name(&off.phase)
    );
    assert_eq!(off.interval_ms, None);
    assert_eq!(
        (off.passes, off.verified_through, off.verified_ranges),
        (0, 0, 0)
    );
    assert_eq!(off.held_group, None);
    assert_eq!(off.store_id, c.store_id());
    assert_eq!(
        (off.head, off.external_through, off.external_ranges),
        (SEALED as u64, SEALED as u64, 8)
    );
    assert_eq!(off.work.scanned_ranges, 0);
    assert_eq!(off.return_work.scanned_ranges, 0);
    server.stop();

    // The interval is bounded, and a refused binding leaves nothing behind.
    let socket = root.join("db.sock");
    for bad in [0, 60_001] {
        assert!(
            try_serve(root, false, TierReadMode::Whole, Some(bad)).is_err(),
            "the scrub accepted {bad} ms"
        );
        assert!(!socket.exists(), "a refused scrub left its socket behind");
    }
    for good in [1, 60_000] {
        let mut server = serve(root, false, TierReadMode::Whole, Some(good));
        let mut c = server.client();
        assert_eq!(c.code_scrub().unwrap().interval_ms, Some(good));
        server.stop();
    }

    // A store without a coded tier cannot enable the scrub at all.
    let bare = temp();
    seed(&bare.path().join("db"), 4);
    let store = Store::open(bare.path().join("db"), StoreOptions::default()).unwrap();
    let plain = Server::bind(store, bare.path().join("db.sock"), ServerOptions::default()).unwrap();
    assert!(
        plain.with_code_scrub(4).is_err(),
        "a store without a coded tier accepted the scrub"
    );
    let uncoded = temp();
    seed(&uncoded.path().join("db"), 8);
    let tier = uncoded.path().join("tier");
    fs::create_dir_all(&tier).unwrap();
    let store = Store::open_bound(
        uncoded.path().join("db"),
        StoreOptions::default(),
        Some(&tier),
    )
    .unwrap();
    let server = Server::bind_with_tier(
        store,
        uncoded.path().join("db.sock"),
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        None,
        TierOptions {
            interval_ms: 1,
            paused: false,
        },
    )
    .unwrap();
    assert!(
        server.with_code_scrub(4).is_err(),
        "an uncoded directory tier accepted the scrub"
    );
}

#[test]
fn only_all_directories_or_one_whole_missing_group_may_be_scrubbed() {
    let dir = sample(SEALED);
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Whole, None);
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    server.stop();

    // One whole absent pair is admissible, but only with the paused tier.
    move_group(root, 1, true);
    assert!(
        try_serve(root, false, TierReadMode::Whole, Some(INTERVAL)).is_err(),
        "an absent pair was scrubbed without the paused tier"
    );
    let mut paused = try_serve(root, true, TierReadMode::Whole, Some(INTERVAL)).unwrap();
    let mut c = paused.client();
    assert_eq!(c.code_scrub().unwrap().held_group, Some(1));
    paused.stop();

    // A second whole absent pair leaves nothing the scrub could verify.
    move_group(root, 2, true);
    assert!(
        try_serve(root, true, TierReadMode::Whole, Some(INTERVAL)).is_err(),
        "a scrub started without exactly one held group"
    );
    let mut unscrubbed = try_serve(root, true, TierReadMode::Whole, None).unwrap();
    unscrubbed.stop();

    // Three absent pairs cannot even open a writable coded store.
    move_group(root, 3, true);
    assert!(
        Store::open_without_full_repair_code(
            root.join("db"),
            StoreOptions::default(),
            &root.join("code")
        )
        .is_err(),
        "a coded store opened with three pairs missing"
    );
    assert!(try_serve(root, true, TierReadMode::Whole, Some(INTERVAL)).is_err());
    assert!(!root.join("db.sock").exists());
}
