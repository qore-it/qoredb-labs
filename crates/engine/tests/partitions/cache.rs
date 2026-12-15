use super::support::*;
use qoredb::TierReadMode;
use qoredb::service::TierOptions;
use std::sync::Barrier;

fn start(db: Store, socket: &Path, paused: bool) -> Running {
    let server = Server::bind_with_tier(
        db,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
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
    Running::spawn(server, socket)
}

fn ready(c: &mut Client, position: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let s = c.tier().unwrap();
        if s.info.through == position && !s.pending {
            return;
        }
        assert!(Instant::now() < deadline, "tier stalled: {s:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn exact(c: &mut Client, cut: &BranchCut, i: usize) {
    let v = c
        .point(
            cut,
            &entity(i),
            Selector::Exact(VersionId {
                transaction: i as u64 + 1,
                ordinal: 0,
            }),
        )
        .unwrap()
        .unwrap();
    assert_eq!(v.version.operation.payload(), Some(payload(i).as_str()));
}

fn auto(dir: &tempfile::TempDir) -> Store {
    Store::open_bound(
        dir.path().join("db"),
        StoreOptions::default(),
        Some(&dir.path().join("tier")),
    )
    .unwrap()
    .with_tier_cache(520)
    .unwrap()
}

fn sample(n: usize) -> tempfile::TempDir {
    let dir = temp();
    fs::create_dir(dir.path().join("tier")).unwrap();
    seed(&dir.path().join("db"), n);
    dir
}

#[test]
fn warmed_reads_cross_connections_and_branches_but_bulk_work_does_not_learn() {
    let dir = sample(16);
    let socket = dir.path().join("db.sock");
    let mut db = auto(&dir);
    db.index_text(None).unwrap();
    let mut server = start(db, &socket, false);
    let mut a = server.client();
    ready(&mut a, 16);
    let mut b = server.client();
    let pin = a.pin("main", None).unwrap();
    let cut = a.pin("main", Some(4)).unwrap();
    a.fork("private", &cut).unwrap();
    let draft = b.pin("private", None).unwrap();
    let cold = a.tier_cache().unwrap();
    assert_eq!((cold.resident_bytes, cold.mode), (0, TierReadMode::Auto));
    let scan = b
        .search(
            &pin,
            "amber",
            &SearchOptions {
                scan: true,
                selector: SearchSelector::All,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(scan.path, SearchPath::Scan);
    assert_eq!(
        b.feed(&pin, 0, PageLimits::default()).unwrap().items.len(),
        16
    );
    assert_eq!(
        a.audit(&pin, 0, PageLimits::default())
            .unwrap()
            .transactions,
        16
    );
    assert_eq!(a.tier_cache().unwrap(), cold);
    let before = a.tier_reads().unwrap();
    exact(&mut a, &pin, 0);
    let missed = a.tier_reads().unwrap();
    assert_eq!(missed.whole_reads - before.whole_reads, 1);
    exact(&mut b, &draft, 1);
    let after = b.tier_reads().unwrap();
    assert_eq!(after.whole_reads, missed.whole_reads);
    assert_eq!(after.frame_reads - missed.frame_reads, 1);
    let shared = b.tier_cache().unwrap();
    assert_eq!(
        (shared.hits, shared.misses, shared.protected_bytes),
        (1, 1, 260)
    );
    assert_eq!(
        shared.saved_bytes,
        missed.whole_bytes - before.whole_bytes - (after.frame_bytes - missed.frame_bytes)
    );
    assert_eq!(a.outcome("w2").unwrap().unwrap().sequence, Some(3));
    assert_eq!(b.commit(&request("w3", mutation(3))).unwrap().sequence, 4);
    assert_eq!(a.tier_cache().unwrap().hits, 3);
    let indexed = b
        .search(
            &pin,
            "amber",
            &SearchOptions {
                selector: SearchSelector::All,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(indexed.path, SearchPath::Index);
    assert_eq!(indexed.items, scan.items);
    assert!(a.tier_cache().unwrap().hits > 3);
    let after = a.tier_cache().unwrap();
    assert_eq!(
        b.feed(&draft, 0, PageLimits::default())
            .unwrap()
            .items
            .len(),
        4
    );
    assert_eq!(a.tier_cache().unwrap(), after);
    assert_eq!(a.tier_reads().unwrap().info.proof_bytes, 0);
    server.stop();
}

#[test]
fn live_transfers_survive_hot_set_shifts_and_rebind_without_persistent_learning() {
    let dir = sample(4);
    let socket = dir.path().join("db.sock");
    let mut server = start(auto(&dir), &socket, false);
    let mut c = server.client();
    ready(&mut c, 4);
    let old = c.pin("main", None).unwrap();
    exact(&mut c, &old, 1);
    exact(&mut c, &old, 2);
    for i in 4..24 {
        commit(&mut c, i);
    }
    ready(&mut c, 24);
    let head = c.pin("main", None).unwrap();
    for i in [4, 8, 12, 16, 20] {
        exact(&mut c, &head, i);
    }
    exact(&mut c, &old, 3);
    let kept = c.tier_cache().unwrap();
    assert_eq!(
        (
            kept.resident_bytes,
            kept.protected_ranges,
            kept.hits,
            kept.evictions
        ),
        (520, 1, 2, 4)
    );
    exact(&mut c, &head, 21);
    exact(&mut c, &head, 8);
    assert_eq!(c.tier_cache().unwrap().demotions, 1);
    // Returning immediately after eviction dislodges the idle protected range.
    exact(&mut c, &old, 0);
    let shifted = c.tier_cache().unwrap();
    assert_eq!(
        (shifted.promotions, shifted.demotions, shifted.misses),
        (2, 2, 8)
    );
    for i in 0..4 {
        exact(&mut c, &head, 8 + i);
        exact(&mut c, &old, i);
    }
    let adapted = c.tier_cache().unwrap();
    assert_eq!((adapted.hits - shifted.hits, adapted.misses), (8, 8));
    assert_eq!(c.info().unwrap().head, 24);
    server.stop();
    let db = auto(&dir);
    assert_eq!(db.frame_index().unwrap().through, 0);
    let cut = db.pin(Some(4)).unwrap();
    db.point(cut, &entity(0), Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(db.tier_cache().unwrap().misses, 1);
    let mut server = start(db, &socket, true);
    let mut c = server.client();
    let empty = c.tier_cache().unwrap();
    assert_eq!(
        (
            empty.budget_bytes,
            empty.misses,
            empty.hits,
            empty.resident_bytes
        ),
        (520, 0, 0, 0)
    );
    exact(&mut c, &old, 0);
    exact(&mut c, &old, 1);
    assert_eq!(c.tier_cache().unwrap().hits, 1);
    assert_eq!(c.tier().unwrap().moves, 0);
    server.stop();
}

#[test]
fn racing_readers_are_charged_once_per_request_and_share_no_payloads() {
    let dir = sample(8);
    let socket = dir.path().join("db.sock");
    let mut server = start(auto(&dir), &socket, false);
    let mut c = server.client();
    ready(&mut c, 8);
    let pin = c.pin("main", None).unwrap();
    let barrier = Barrier::new(8);
    thread::scope(|group| {
        for i in 0..8 {
            let mut reader = server.client();
            let cut = &pin;
            let barrier = &barrier;
            group.spawn(move || {
                barrier.wait();
                for k in 0..8 {
                    exact(&mut reader, cut, (i + k) % 8);
                }
            });
        }
    });
    let cache = c.tier_cache().unwrap();
    let reads = c.tier_reads().unwrap();
    assert_eq!(cache.hits + cache.misses, 64);
    assert_eq!(
        (cache.admissions, cache.evictions, cache.resident_ranges),
        (2, 0, 2)
    );
    assert_eq!(cache.misses, 2 + cache.races);
    assert_eq!(
        (reads.whole_reads, reads.frame_reads),
        (cache.misses, cache.hits)
    );
    assert_eq!(c.tier().unwrap().object_reads, 64);
    assert_eq!(reads.info.proof_bytes, 0);
    server.stop();
}
