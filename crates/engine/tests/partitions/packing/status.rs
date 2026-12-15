//! Packing readiness, per-mode winners and exact replay from packed ranges.
use super::*;
use qoredb::service::FramePacking;

#[test]
fn packing_requires_partitioned_compaction_before_it_can_be_selected() {
    let dir = temp();
    let db = dir.path().join("db");
    let socket = dir.path().join("db.sock");
    drop(Store::create(&db, StoreOptions::default()).unwrap());

    // A plain store has neither a partition worker nor compact sealing.
    for mode in [FramePacking::Independent, FramePacking::Temporal] {
        let server = Server::bind(
            Store::open(&db, StoreOptions::default()).unwrap(),
            &socket,
            ServerOptions::default(),
        )
        .unwrap();
        assert!(server.with_frame_packing(mode).is_err());
        assert!(!socket.exists(), "a refused bind leaves no socket");
    }

    // Partitioning alone is still not enough: packing needs compact sealing.
    let server = Server::bind_partitioned(
        Store::open(&db, StoreOptions::default()).unwrap(),
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        PartitionOptions {
            rows: 2,
            hot_rows: 0,
            interval_ms: 1,
        },
    )
    .unwrap();
    assert!(
        server
            .with_frame_packing(FramePacking::Independent)
            .is_err()
    );
    assert!(!socket.exists());

    // Off is the control mode: it serves and moves ranges but records nothing.
    let objects = dir.path().join("objects");
    fs::create_dir(&objects).unwrap();
    let server = Server::bind_with_tier(
        Store::open_bound(&db, StoreOptions::default(), Some(&objects)).unwrap(),
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows: 2,
            hot_rows: 0,
            interval_ms: 1,
        }),
        qoredb::service::TierOptions {
            interval_ms: 1,
            paused: false,
        },
    )
    .unwrap()
    .with_compact_sealing()
    .unwrap()
    .with_frame_packing(FramePacking::Off)
    .unwrap();
    let mut running = Running::spawn(server, &socket);
    let mut c = running.client();
    for i in 0..8 {
        commit(&mut c, i);
    }
    wait_packed(&mut c, 8);

    let info = c.info().unwrap();
    let status = c.packing().unwrap();
    assert_eq!(status.store_id, info.store_id);
    assert!(matches!(&status.mode, FramePacking::Off));
    assert!(
        !status.packed_layout,
        "compact history without packing is not marked packed"
    );
    assert_eq!((status.head, status.through), (8, 8));
    assert_eq!(
        (
            status.batches,
            status.transactions,
            status.independent,
            status.temporal,
            status.unchanged,
        ),
        (0, 0, 0, 0, 0)
    );
    assert_eq!(
        status.input_bytes + status.output_bytes + status.saved_bytes + status.anchor_bytes,
        0,
        "since-bind counters are only visible with packing enabled"
    );
    let totals = c.compaction().unwrap();
    assert!(totals.enabled && totals.compact_layout);
    assert_eq!(c.partitions().unwrap().moved_transactions, 8);
    let cut = c.pin("main", None).unwrap();
    assert_latest(&mut c, &cut, 8);
    running.stop();
}

#[test]
fn independent_packing_wins_every_frame_and_replays_every_version() {
    let base = format!("packtoken {}", noise(21, 8180));
    let writes: Vec<(String, String)> = (0..8)
        .map(|i| {
            let payload = if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 50 + i as u64, 24)
            };
            ("pack/doc".into(), payload)
        })
        .collect();
    let (_dir, mut server, mut c) = packed(&writes, ROWS, FramePacking::Independent);
    assert_packed_status(&mut c, 8, FramePacking::Independent);

    let status = c.packing().unwrap();
    assert_eq!((status.batches, status.transactions), (2, 8));
    assert_eq!(
        (status.independent, status.temporal, status.unchanged),
        (8, 0, 0),
        "independent Zstd must beat the compact representation on every frame"
    );
    assert_eq!(status.anchor_bytes, 0);
    let input = status.input_bytes;
    let output = status.output_bytes;
    assert!(output < input, "independent winners must save bytes");
    assert_eq!(status.saved_bytes, input - output);
    let partitions = c.partitions().unwrap();
    assert_eq!(
        output, partitions.info.stored_frame_bytes,
        "installed winners are the only stored frame bytes once fully sealed"
    );
    assert_eq!(
        partitions.info.packed_frame_bytes,
        partitions.info.stored_frame_bytes
    );

    let cut = c.pin("main", None).unwrap();
    let expected = key_payloads(&writes, "pack/doc");
    assert_history(&mut c, &cut, "pack/doc", &expected);
    let hits = c
        .search(
            &cut,
            "packtoken",
            &SearchOptions {
                selector: SearchSelector::All,
                scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(hits.total_hits, 8);
    let mut got: Vec<String> = hits
        .items
        .iter()
        .map(|h| h.version.version.operation.payload().unwrap().to_owned())
        .collect();
    let mut want = expected.clone();
    got.sort();
    want.sort();
    assert_eq!(got, want, "search must decode every packed winner");
    server.stop();
}

#[test]
fn temporal_packing_accounts_for_anchors_and_replays_every_version() {
    let base = format!("packtoken {}", noise(31, 8180));
    let writes: Vec<(String, String)> = (0..8)
        .map(|i| {
            let payload = if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 80 + i as u64, 24)
            };
            ("pack/doc".into(), payload)
        })
        .collect();
    let (_dir, mut server, mut c) = packed(&writes, ROWS, FramePacking::Temporal);
    assert_packed_status(&mut c, 8, FramePacking::Temporal);

    let status = c.packing().unwrap();
    assert_eq!((status.batches, status.transactions), (2, 8));
    assert_eq!(
        status.temporal, 4,
        "per four-frame range the base, its dependent, the chained refusal and its dependent"
    );
    assert_eq!(
        status.independent + status.unchanged,
        4,
        "the other half keeps an independent representation"
    );
    assert_eq!(
        status.independent + status.unchanged + status.temporal,
        status.transactions
    );
    let anchors = status.anchor_bytes;
    assert!(anchors > 0, "each dictionary record charges its base frame");
    assert!(anchors < status.input_bytes);
    let input = status.input_bytes;
    let output = status.output_bytes;
    assert!(output < input);
    assert_eq!(status.saved_bytes, input - output);
    let partitions = c.partitions().unwrap();
    assert_eq!(output, partitions.info.stored_frame_bytes);
    assert_eq!(
        partitions.info.packed_frame_bytes,
        partitions.info.stored_frame_bytes
    );

    let cut = c.pin("main", None).unwrap();
    let expected = key_payloads(&writes, "pack/doc");
    assert_history(&mut c, &cut, "pack/doc", &expected);
    let hits = c
        .search(
            &cut,
            "packtoken",
            &SearchOptions {
                selector: SearchSelector::One(Selector::Latest),
                scan: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(hits.total_hits, 1);
    assert_eq!(
        hits.items[0].version.version.operation.payload(),
        Some(expected.last().unwrap().as_str())
    );
    server.stop();
}
