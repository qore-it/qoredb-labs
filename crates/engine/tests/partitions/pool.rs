use crate::support::*;
use qoredb::backup::{BackupOptions, backup_pool, restore};
use qoredb::service::{TierOptions, TierPoolStatus};
use qoredb::{PoolRepairOptions, TierReadMode};

fn sample() -> tempfile::TempDir {
    let temp = temp();
    let root = temp.path();
    seed(&root.join("db"), 32);
    for i in 0..8 {
        fs::create_dir_all(member(root, i)).unwrap();
    }
    temp
}

fn member(root: &Path, index: usize) -> PathBuf {
    root.join(format!("pool/slot-{index}"))
}

fn open(root: &Path) -> Store {
    Store::open_without_full_repair_pool(
        root.join("db"),
        StoreOptions::default(),
        &root.join("pool"),
    )
    .unwrap()
}

fn serve(root: &Path, paused: bool, mode: TierReadMode) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = open(root).with_tier_reads(mode).unwrap();
    let server = Server::bind_with_tier(
        store,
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
    )?;
    Ok(Running::spawn(server, &socket))
}

fn ready(c: &mut Client) -> TierPoolStatus {
    let until = Instant::now() + WAIT;
    loop {
        let s = c.tier_pool().unwrap();
        if s.external_through == 32 {
            return s;
        }
        assert!(Instant::now() < until, "stalled: {s:?}");
        thread::sleep(Duration::from_millis(4));
    }
}

fn move_members(root: &Path, mask: u8, hide: bool) {
    for i in 0..8 {
        if mask & (1 << i) != 0 {
            let from = member(root, i);
            let to = root.join(format!("offline-{i}"));
            if hide {
                fs::rename(from, to).unwrap();
            } else {
                fs::rename(to, from).unwrap();
            }
        }
    }
}

fn assert_history(c: &mut Client, pin: &BranchCut) {
    let page = c.feed(pin, 0, PageLimits::default()).unwrap();
    assert_eq!(page.items.len(), 32);
    for (i, tx) in page.items.iter().enumerate() {
        assert_eq!(tx.sequence, i as u64 + 1);
        assert_eq!(
            tx.events[0].version.operation.payload(),
            Some(payload(i).as_str())
        );
    }
    assert_eq!(
        c.audit(pin, 0, PageLimits::default()).unwrap().transactions,
        32
    );
}

#[test]
fn paired_outages_keep_cuts_retries_and_stream_positions_through_reopen() {
    let dir = sample();
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Frame).unwrap();
    let mut c = server.client();
    let initial = ready(&mut c);
    assert_eq!(
        (initial.available_mask, initial.replicas, initial.created),
        (255, 3, 24)
    );
    assert_eq!(initial.written_bytes, 3 * initial.external_bytes);
    assert_eq!(initial.readback_bytes, initial.written_bytes);
    let pin = c.pin("main", None).unwrap();
    c.fork("private", &pin).unwrap();
    let fork = c.pin("private", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let delivery = c.poll("consumer", PageLimits::default(), 0).unwrap();
    server.stop();
    let mut written = 32;
    for a in 0..4 {
        for b in a + 1..4 {
            let unavailable = (3 << (2 * a)) | (3 << (2 * b));
            move_members(root, unavailable, true);
            assert!(serve(root, false, TierReadMode::Frame).is_err());
            assert!(!root.join("db.sock").exists());
            let mut degraded = serve(root, true, TierReadMode::Frame).unwrap();
            let mut c = degraded.client();
            let status = c.tier_pool().unwrap();
            assert_eq!(
                (status.available_mask, status.read_attempts),
                (!unavailable, 0)
            );
            assert_history(&mut c, &pin);
            assert_latest(&mut c, &fork, 32);
            assert_eq!(commit(&mut c, 1).sequence, 2);
            assert_eq!(
                c.poll("consumer", PageLimits::default(), 0).unwrap(),
                delivery
            );
            commit(&mut c, written);
            written += 1;
            let reads = c.tier_reads().unwrap();
            let all = c.tier_pool().unwrap();
            assert_eq!(reads.info.through, 32);
            assert_eq!(all.read_attempts, all.verified_reads + all.missing);
            assert_eq!(all.verified_reads, reads.frame_reads + reads.whole_reads);
            assert_eq!(all.read_bytes, reads.frame_bytes + reads.whole_bytes);
            assert_eq!(all.created, 0);
            assert_eq!(all.head, written as u64);
            degraded.stop();
            assert!(
                Store::repair_pool(
                    root.join("db"),
                    Default::default(),
                    &root.join("pool"),
                    Default::default()
                )
                .is_err()
            );
            move_members(root, unavailable, false);
        }
    }
    let mut resumed = serve(root, true, TierReadMode::Whole).unwrap();
    let mut c = resumed.client();
    assert_eq!(c.ack("consumer", &delivery.token.unwrap()).unwrap().lag, 6);
    let head = c.pin("main", None).unwrap();
    assert_latest(&mut c, &head, written);
    assert_eq!(
        c.audit(&head, 0, PageLimits::default())
            .unwrap()
            .transactions,
        38
    );
    resumed.stop();
}

#[test]
fn losing_an_attached_member_does_not_serve_from_its_retired_descriptor() {
    let dir = sample();
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Auto).unwrap();
    let mut c = server.client();
    ready(&mut c);
    let cut = c.pin("main", Some(4)).unwrap();
    let first = point(&mut c, &cut, &entity(0), Selector::Latest).unwrap();
    assert_eq!(c.tier_cache().unwrap().admissions, 1);
    let mut failovers = 0;
    for pair in 0..4 {
        let mask = 3 << (2 * pair);
        move_members(root, mask, true);
        let before = c.tier_pool().unwrap();
        assert_eq!(before.available_mask, !mask);
        assert_eq!(
            point(&mut c, &cut, &entity(0), Selector::Latest),
            Some(first.clone())
        );
        let after = c.tier_pool().unwrap();
        failovers += after.failovers - before.failovers;
        move_members(root, mask, false);
    }
    assert_eq!(failovers, 1);
    assert_eq!(c.tier_cache().unwrap().hits, 4);
    server.stop();
}

#[test]
fn degraded_portable_backup_rehydrates_once_and_members_are_explicit() {
    let dir = sample();
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Frame).unwrap();
    let mut c = server.client();
    ready(&mut c);
    let head = c.pin("main", None).unwrap();
    let feed = c.feed(&head, 0, PageLimits::default()).unwrap();
    server.stop();
    let pool = root.join("pool");
    let db = root.join("db");
    let cfg = BackupOptions::default();
    assert!(backup_pool(&db, &pool.join("inside"), cfg, &pool).is_err());
    move_members(root, 0b00001111, true);
    let package = root.join("portable");
    backup_pool(&db, &package, cfg, &pool).unwrap();
    move_members(root, 0b00010000, true);
    assert!(Store::open_pool(&db, Default::default(), &pool).is_err());
    let restored = root.join("detached");
    restore(&package, &restored, cfg).unwrap();
    let mut copy = Running::legacy(&root.join("copy.sock"), &restored, Legacy::Bind);
    let mut reader = copy.client();
    assert_eq!(
        reader.feed(&head, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    let s = reader.tier_pool().unwrap();
    assert!(!s.enabled);
    assert_eq!(
        (s.external_through, s.replicas, s.available_mask),
        (0, 0, 0)
    );
    copy.stop();
}

#[test]
fn directory_aliases_and_invalid_pages_are_refused_without_writing() {
    let dir = sample();
    let root = dir.path();
    let pool = root.join("pool");
    let db = root.join("db");
    let source = member(root, 1);
    assert!(
        open(root)
            .with_tier_mirror(&source, Default::default())
            .is_err()
    );
    for request in [
        PoolRepairOptions {
            source_dir: Some(&source),
            ..Default::default()
        },
        PoolRepairOptions {
            member: Some(8),
            ..Default::default()
        },
        PoolRepairOptions {
            after: 1,
            ..Default::default()
        },
        PoolRepairOptions {
            ranges: 0,
            ..Default::default()
        },
        PoolRepairOptions {
            ranges: 257,
            ..Default::default()
        },
        PoolRepairOptions {
            member: Some(0),
            source_dir: Some(root),
            ..Default::default()
        },
    ] {
        assert!(Store::repair_pool(&db, Default::default(), &pool, request).is_err());
    }
    for n in 0..8 {
        assert_eq!(fs::read_dir(member(root, n)).unwrap().count(), 0);
    }
    fs::remove_dir(member(root, 2)).unwrap();
    std::os::unix::fs::symlink(&source, member(root, 2)).unwrap();
    assert!(Store::open_pool(&db, Default::default(), &pool).is_err());
}
