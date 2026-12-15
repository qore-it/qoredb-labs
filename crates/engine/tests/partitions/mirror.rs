use crate::support::*;
use qoredb::service::{TierMirrorStatus, TierOptions};
use qoredb::{MirrorOptions, TierReadMode};

fn sample(n: usize) -> tempfile::TempDir {
    let dir = temp();
    seed(&dir.path().join("db"), n);
    for d in ["primary", "second"] {
        fs::create_dir(dir.path().join(d)).unwrap();
    }
    dir
}

fn opened(root: &Path) -> Store {
    Store::open_bound(
        root.join("db"),
        StoreOptions::default(),
        Some(&root.join("primary")),
    )
    .unwrap()
}

fn launch(root: &Path, mode: TierReadMode, limit: Option<u64>, paused: bool) -> Running {
    let store = opened(root);
    let store = if let Some(max_bytes) = limit {
        store
            .with_tier_mirror(
                &root.join("second"),
                MirrorOptions {
                    interval_ms: 25,
                    max_bytes,
                },
            )
            .unwrap()
    } else {
        store
    };
    let socket = root.join("db.sock");
    let server = Server::bind_with_tier(
        store.with_tier_reads(mode).unwrap(),
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        (!paused).then_some(PartitionOptions {
            rows: 4,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused,
        },
    )
    .unwrap();
    Running::spawn(server, &socket)
}

fn wait(c: &mut Client, done: impl Fn(&TierMirrorStatus) -> bool) -> TierMirrorStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let s = c.tier_mirror().unwrap();
        if done(&s) {
            return s;
        }
        assert!(Instant::now() < deadline, "protection stalled: {s:?}");
        thread::sleep(Duration::from_millis(3));
    }
}

fn one(path: &Path) -> PathBuf {
    fs::read_dir(path).unwrap().next().unwrap().unwrap().path()
}

#[test]
fn online_repair_preserves_branch_delivery_retry_and_proofs_while_writes_continue() {
    let dir = sample(4);
    let root = dir.path();
    let mut server = launch(root, TierReadMode::Frame, Some(u64::MAX), false);
    let mut c = server.client();
    let s = wait(&mut c, |s| s.through == 4 && s.passes > 0);
    assert_eq!(
        (s.work.created, s.work.written_bytes),
        (1, s.external_bytes)
    );
    let primary = one(&root.join("primary"));
    let secondary = one(&root.join("second"));
    let original = fs::read(&primary).unwrap();
    assert_eq!(fs::read(&secondary).unwrap(), original);
    let pin = c.pin("main", None).unwrap();
    c.fork("draft", &pin).unwrap();
    let inherited = c.pin("draft", None).unwrap();
    c.subscribe("outstanding", 0).unwrap();
    let delivery = c.poll("outstanding", PageLimits::default(), 0).unwrap();
    let proof = c.tier_reads().unwrap();
    server.stop();

    // Scrub a damaged mirror while the primary serves live writes.
    let mut damaged = original.clone();
    damaged[9] ^= 1;
    fs::write(&secondary, damaged).unwrap();
    server = launch(root, TierReadMode::Frame, Some(u64::MAX), false);
    c = server.client();
    let mut w = server.client();
    for i in 4..20 {
        commit(&mut w, i);
    }
    let s = wait(&mut c, |s| s.through == 20 && s.work.repaired_mirror == 1);
    assert_eq!(s.work.created, 4);
    assert_eq!(s.work.written_bytes, s.external_bytes);
    assert_eq!(fs::read(&secondary).unwrap(), original);
    let reads = c.tier_reads().unwrap();
    assert_eq!((reads.whole_reads, reads.frame_reads), (0, 0));
    assert!(reads.info.proof_bytes > proof.info.proof_bytes);
    assert_eq!(reads.info.through, 20);
    // One lost primary; the maintenance lane must renew it before a point is attempted.
    fs::remove_file(&primary).unwrap();
    let fixed = wait(&mut c, |s| s.work.repaired_primary == 1);
    assert_eq!(
        fixed.work.written_bytes,
        s.external_bytes + original.len() as u64
    );
    assert_eq!(fs::read(&primary).unwrap(), original);
    assert_eq!(c.tier_reads().unwrap().info, reads.info);
    assert_latest(&mut c, &pin, 4);
    assert_latest(&mut c, &inherited, 4);
    let ack = w
        .branch_transact(
            &inherited,
            &TransactionRequest {
                request_id: "branch-override".into(),
                conditions: vec![],
                mutations: vec![put(&entity(1), "local", 200)],
            },
        )
        .unwrap();
    assert_eq!(ack.outcome.status, TransactionStatus::Committed);
    let latest = c.pin("draft", None).unwrap();
    assert_eq!(
        point(&mut c, &latest, &entity(1), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some("local")
    );
    assert_latest(&mut c, &pin, 4);
    assert_eq!(
        c.poll("outstanding", PageLimits::default(), 0).unwrap(),
        delivery
    );
    assert_eq!(
        c.ack("outstanding", &delivery.token.unwrap()).unwrap().lag,
        16
    );
    assert_eq!(commit(&mut w, 1).sequence, 2);
    let head = c.pin("main", None).unwrap();
    assert_eq!(head.sequence, 20);
    assert_eq!(
        c.audit(&head, 0, PageLimits::default())
            .unwrap()
            .transactions,
        20
    );
    server.stop();
}

#[test]
fn cap_preserves_a_whole_prefix_and_rebind_reuses_valid_bytes() {
    let dir = sample(4);
    let root = dir.path();
    let mut disabled = launch(root, TierReadMode::Whole, None, false);
    let mut c = disabled.client();
    let first = wait(&mut c, |s| s.external_through == 4);
    assert!(!first.pending && first.options.is_none());
    assert_eq!(first.work.checked_ranges, 0);
    for i in 4..12 {
        commit(&mut c, i);
    }
    wait(&mut c, |s| s.external_through == 12);
    disabled.stop();
    let second = root.join("second");
    for budget in [first.external_bytes - 1, first.external_bytes] {
        let mut server = launch(root, TierReadMode::Auto, Some(budget), true);
        let mut c = server.client();
        let s = wait(&mut c, |s| s.limited);
        let count = u64::from(budget == first.external_bytes);
        assert!(s.pending && s.limited);
        assert_eq!(
            (s.ranges, s.through, s.work.created, s.bytes),
            (count, 4 * count, count, count * first.external_bytes)
        );
        assert_eq!(fs::read_dir(&second).unwrap().count() as u64, count);
        if count == 1 {
            let path = one(&second);
            fs::remove_file(&path).unwrap();
            wait(&mut c, |s| s.work.created == 2);
            assert!(path.is_file());
        }
        assert_eq!(c.tier_cache().unwrap().misses, 0);
        assert_eq!(c.tier().unwrap().object_reads, 0);
        server.stop();
    }
    let mut server = launch(root, TierReadMode::Auto, Some(u64::MAX), true);
    let mut c = server.client();
    let s = wait(&mut c, |s| s.passes >= 2);
    assert!(!s.limited && !s.pending);
    assert_eq!(s.work.created, 2);
    assert_eq!(
        s.work.written_bytes,
        s.external_bytes - first.external_bytes
    );
    assert_eq!(s.bytes, s.external_bytes);
    assert_eq!(c.tier_cache().unwrap().resident_bytes, 0);
    let pin = c.pin("main", Some(4)).unwrap();
    assert_latest(&mut c, &pin, 4);
    assert!(c.tier_cache().unwrap().hits > 0);
    server.stop();
}

#[test]
fn no_shared_failure_path_is_accepted_as_a_second_directory() {
    let dir = sample(0);
    let root = dir.path();
    fs::create_dir(root.join("primary/nested")).unwrap();
    fs::create_dir(root.join("db/nested")).unwrap();
    std::os::unix::fs::symlink(root.join("second"), root.join("link")).unwrap();
    for bad in [
        "db",
        "db/nested",
        "primary",
        "primary/nested",
        "link",
        "missing",
        "",
    ] {
        assert!(
            opened(root)
                .with_tier_mirror(&root.join(bad), Default::default())
                .is_err(),
            "{bad}"
        );
    }
    for (interval_ms, max_bytes) in [(0, 1), (60001, 1), (10, 0)] {
        assert!(
            opened(root)
                .with_tier_mirror(
                    &root.join("second"),
                    MirrorOptions {
                        interval_ms,
                        max_bytes
                    }
                )
                .is_err()
        );
    }
    let unbound = Store::open(root.join("db"), StoreOptions::default()).unwrap();
    assert!(
        unbound
            .with_tier_mirror(&root.join("second"), Default::default())
            .is_err()
    );
}
