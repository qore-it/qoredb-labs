//! Packed ranges through coded pairs, degraded binds and portable backup.
use super::*;
use qoredb::TierReadMode;
use qoredb::backup::{BackupOptions, backup_code, restore};
use qoredb::service::{FramePacking, TierOptions};

fn member(root: &Path, index: usize) -> PathBuf {
    root.join(format!("code/slot-{index}"))
}

fn hide_pair(root: &Path, pair: usize, hide: bool) {
    for index in 2 * pair..2 * pair + 2 {
        let from = member(root, index);
        let to = root.join(format!("offline-{index}"));
        if hide {
            fs::rename(from, to).unwrap();
        } else {
            fs::rename(to, from).unwrap();
        }
    }
}

fn sample() -> (tempfile::TempDir, String, Vec<String>) {
    let dir = temp();
    let root = dir.path().join("db");
    let key = "pack/coded".to_string();
    let base = format!("packtoken {}", noise(151, 4096));
    let writes: Vec<String> = (0..16)
        .map(|i| {
            if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 160 + i as u64, 12)
            }
        })
        .collect();
    {
        let mut store = Store::create(&root, StoreOptions::default()).unwrap();
        for (i, payload) in writes.iter().enumerate() {
            write_store(&mut store, &key, payload, i as i64 + 1);
        }
    }
    for index in 0..8 {
        fs::create_dir_all(member(dir.path(), index)).unwrap();
    }
    (dir, key, writes)
}

fn serve(root: &Path, paused: bool, reads: TierReadMode) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = Store::open_without_full_repair_code(
        root.join("db"),
        StoreOptions::default(),
        &root.join("code"),
    )
    .unwrap()
    .with_tier_reads(reads)
    .unwrap();
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        (!paused).then_some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused,
        },
    )?;
    let server = if paused {
        server
    } else {
        server
            .with_compact_sealing()?
            .with_frame_packing(FramePacking::Temporal)?
    };
    Ok(Running::spawn(server, &socket))
}

fn ready(c: &mut Client) {
    wait_for(
        "coded sealing",
        || c.tier_code().unwrap(),
        |s| s.external_through == 16,
    );
    wait_packed(c, 16);
    wait_for(
        "coded proofs",
        || c.tier_reads().unwrap(),
        |s| s.info.external_through == 16 && s.info.through == 16 && !s.pending,
    );
}

#[test]
fn packed_coded_history_serves_paired_outages_and_restores_portably() {
    let (dir, key, writes) = sample();
    let root = dir.path();
    let (db, code, socket) = (root.join("db"), root.join("code"), root.join("db.sock"));
    let mut server = serve(root, false, TierReadMode::Frame).unwrap();
    let mut c = server.client();
    ready(&mut c);
    let state = c.tier_code().unwrap();
    assert!(state.enabled);
    assert_eq!((state.shards, state.available_mask), (4, 255));
    let pin = c.pin("main", None).unwrap();
    let feed = c.feed(&pin, 0, PageLimits::default()).unwrap();
    assert_eq!(
        c.audit(&pin, 0, PageLimits::default())
            .unwrap()
            .transactions,
        16
    );
    let exact = point(
        &mut c,
        &pin,
        &key,
        Selector::Exact(VersionId {
            transaction: 2,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(exact.version.operation.payload(), Some(writes[1].as_str()));
    let retry = CommitRequest {
        request_id: "coded-retry".into(),
        mutations: vec![put(&key, &writes[1], 100)],
    };
    let retried = c.commit(&retry).unwrap();
    assert_eq!(retried.sequence, 17);
    server.stop();

    // One affected pair: an active sealer is refused, a paused bind serves.
    hide_pair(root, 0, true);
    assert!(serve(root, false, TierReadMode::Frame).is_err());
    assert!(!socket.exists());
    let mut degraded = serve(root, true, TierReadMode::Frame).unwrap();
    let mut d = degraded.client();
    assert_eq!(d.tier_code().unwrap().available_mask, !0b11u8);
    let status = d.packing().unwrap();
    assert!(status.packed_layout);
    assert!(matches!(&status.mode, FramePacking::Off));
    assert_eq!((status.head, status.through), (17, 16));
    assert_eq!(
        point(
            &mut d,
            &pin,
            &key,
            Selector::Exact(VersionId {
                transaction: 2,
                ordinal: 0,
            }),
        )
        .unwrap(),
        exact
    );
    assert_eq!(
        d.feed(&pin, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    assert_eq!(
        d.audit(&pin, 0, PageLimits::default())
            .unwrap()
            .transactions,
        16
    );
    assert_eq!(d.commit(&retry).unwrap(), retried);
    assert_eq!(
        write(&mut d, "hot-1", &key, &noise(170, 1024), 101).sequence,
        18
    );
    degraded.stop();

    // Two affected pairs still reconstruct every packed range.
    hide_pair(root, 1, true);
    let mut degraded = serve(root, true, TierReadMode::Frame).unwrap();
    let mut d = degraded.client();
    assert_eq!(d.tier_code().unwrap().available_mask, !0b1111u8);
    assert_eq!(
        point(
            &mut d,
            &pin,
            &key,
            Selector::Exact(VersionId {
                transaction: 2,
                ordinal: 0,
            }),
        )
        .unwrap(),
        exact
    );
    assert_eq!(
        d.feed(&pin, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    assert_eq!(d.commit(&retry).unwrap(), retried);
    assert_eq!(
        write(&mut d, "hot-2", &key, &noise(171, 1024), 102).sequence,
        19
    );
    degraded.stop();

    // A third affected pair cannot open, and no socket is left behind.
    hide_pair(root, 2, true);
    assert!(Store::open_without_full_repair_code(&db, StoreOptions::default(), &code).is_err());
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    assert!(!socket.exists());
    hide_pair(root, 2, false);

    // Two surviving pairs package the packed history and hot tail portably.
    let package = root.join("portable");
    backup_code(&db, &package, BackupOptions::default(), &code).unwrap();
    let detached = root.join("detached");
    restore(&package, &detached, BackupOptions::default()).unwrap();
    let mut copy = Running::legacy(&root.join("copy.sock"), &detached, Legacy::Bind);
    let mut r = copy.client();
    let status = r.packing().unwrap();
    assert!(status.packed_layout);
    assert!(matches!(&status.mode, FramePacking::Off));
    assert_eq!((status.head, status.through), (19, 16));
    assert_eq!(
        status.batches
            + status.transactions
            + status.independent
            + status.temporal
            + status.unchanged
            + status.input_bytes
            + status.output_bytes
            + status.saved_bytes
            + status.anchor_bytes,
        0
    );
    assert_eq!(
        r.feed(&pin, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    assert_eq!(
        r.audit(&pin, 0, PageLimits::default())
            .unwrap()
            .transactions,
        16
    );
    assert_eq!(
        point(
            &mut r,
            &pin,
            &key,
            Selector::Exact(VersionId {
                transaction: 2,
                ordinal: 0,
            }),
        )
        .unwrap(),
        exact
    );
    assert_history(&mut r, &pin, &key, &writes);
    assert_eq!(r.commit(&retry).unwrap(), retried);
    assert_eq!(
        write(&mut r, "copy-write", &key, &noise(172, 1024), 103).sequence,
        20
    );
    copy.stop();
    hide_pair(root, 0, false);
    hide_pair(root, 1, false);
}
