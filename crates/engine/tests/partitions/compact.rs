use crate::support::*;
use qoredb::backup::{backup_pool, restore};
use qoredb::service::TierOptions;
use qoredb::{PoolRepairOptions, TierReadMode};

fn serve(root: &Path, mode: TierReadMode) -> Running {
    let pool = root.join("pool");
    let socket = root.join("db.sock");
    let db = Store::open_pool(root.join("db"), Default::default(), &pool)
        .unwrap()
        .with_tier_reads(mode)
        .unwrap();
    let s = Server::bind_with_tier(
        db,
        &socket,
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
            paused: false,
        },
    )
    .unwrap()
    .with_compact_sealing()
    .unwrap();
    Running::spawn(s, &socket)
}

fn catch_up(c: &mut Client, head: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let s = c.tier_pool().unwrap();
        if s.external_through == head {
            return;
        }
        assert!(Instant::now() < deadline, "sealing stalled: {s:?}");
        thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn compact_sealing_needs_a_worker_and_does_not_leave_a_socket_on_refusal() {
    let dir = temp();
    let db = Store::create(dir.path().join("db"), Default::default()).unwrap();
    let socket = dir.path().join("db.sock");
    let s = Server::bind(db, &socket, Default::default()).unwrap();
    assert!(s.with_compact_sealing().is_err());
    assert!(!socket.exists());
}

#[test]
fn compact_pool_preserves_old_delivery_search_and_branch_pins_through_repair() {
    for mode in [TierReadMode::Frame, TierReadMode::Auto] {
        let dir = temp();
        let root = dir.path();
        let db = root.join("db");
        let socket = root.join("db.sock");
        let pool = root.join("pool");
        for i in 0..8 {
            fs::create_dir_all(pool.join(format!("slot-{i}"))).unwrap();
        }
        seed(&db, 24);
        let mut store = Store::open(&db, Default::default()).unwrap();
        store.index_text(None).unwrap();
        drop(store);
        let mut original = Running::legacy(&socket, &db, Legacy::Bind);
        let mut reader = original.client();
        let cut = reader.pin("main", None).unwrap();
        reader.fork("draft", &cut).unwrap();
        let inherited = reader.pin("draft", None).unwrap();
        reader.subscribe("consumer", 0).unwrap();
        let limits = PageLimits {
            rows: 5,
            ..Default::default()
        };
        let outstanding = reader.poll("consumer", limits, 0).unwrap();
        let old = reader.info().unwrap();
        let before = reader.feed(&cut, 0, limits).unwrap();
        original.stop();

        let mut server = serve(root, mode);
        let mut c = server.client();
        catch_up(&mut c, 24);
        let totals = c.compaction().unwrap();
        assert!(totals.enabled && totals.compact_layout);
        assert_eq!(
            (
                totals.batches,
                totals.transactions,
                totals.compacted,
                totals.preserved
            ),
            (6, 24, 24, 0)
        );
        assert_eq!(totals.input_bytes, old.stored_frame_bytes);
        assert_eq!(totals.output_bytes, c.info().unwrap().stored_frame_bytes);
        assert_eq!(totals.saved_bytes, totals.input_bytes - totals.output_bytes);
        assert_eq!(c.partitions().unwrap().moved_bytes, totals.output_bytes);
        assert_eq!(
            c.tier_pool().unwrap().written_bytes,
            3 * (totals.output_bytes + 6 * (80 + 16))
        );
        let page = c.feed(&cut, 0, limits).unwrap();
        assert_eq!(page.items, before.items);
        assert_eq!(
            (page.next, page.decoded_bytes),
            (before.next, before.decoded_bytes)
        );
        assert_eq!(c.poll("consumer", limits, 0).unwrap(), outstanding);
        assert_latest(&mut c, &inherited, 24);
        assert_same_answer(&mut c, &cut, "amber", SearchSelector::All, 24);
        assert_eq!(commit(&mut c, 4).sequence, 5);
        for i in 24..32 {
            commit(&mut c, i);
        }
        catch_up(&mut c, 32);
        let covered = c.tier_reads().unwrap().info;
        assert_eq!(
            covered.through,
            if mode == TierReadMode::Frame { 32 } else { 0 }
        );
        assert_latest(&mut c, &inherited, 24);
        server.stop();

        let (target, files) = (0..8)
            .map(|i| {
                let files: Vec<_> = fs::read_dir(pool.join(format!("slot-{i}")))
                    .unwrap()
                    .map(|d| d.unwrap().path())
                    .collect();
                (i, files)
            })
            .max_by_key(|(_, files)| files.len())
            .unwrap();
        let expected: u64 = files.iter().map(|p| p.metadata().unwrap().len()).sum();
        for file in files {
            fs::remove_file(file).unwrap();
        }
        let mut loads = [0; 8];
        let mut after = 0;
        let mut written = 0;
        loop {
            let request = PoolRepairOptions {
                after,
                ranges: 2,
                member: Some(target),
                source_dir: None,
            };
            let r = Store::repair_pool_balanced(&db, Default::default(), &pool, request, loads)
                .unwrap();
            assert_eq!(r.page.scanned_ranges, 2);
            for (i, cost) in r.page.members.iter().enumerate() {
                if i != target as usize {
                    loads[i] += cost.read_bytes;
                }
                written += cost.written_bytes;
            }
            assert_eq!(r.donor_load, loads);
            let Some(next) = r.page.next else { break };
            assert!(next > after);
            after = next;
        }
        assert_eq!(loads.iter().sum::<u64>(), expected);
        assert_eq!(written, expected);
        let package = root.join("package");
        let copy = root.join("restored");
        backup_pool(&db, &package, Default::default(), &pool).unwrap();
        restore(&package, &copy, Default::default()).unwrap();
        let mut detached = Running::legacy(&socket, &copy, Legacy::Bind);
        let mut c = detached.client();
        let status = c.compaction().unwrap();
        assert!(status.compact_layout && !status.enabled);
        assert_eq!(
            (status.through, status.saved_bytes, status.batches),
            (32, 0, 0)
        );
        assert_eq!(c.tier().unwrap().info.through, 0);
        assert_eq!(c.poll("consumer", limits, 0).unwrap(), outstanding);
        assert_eq!(
            c.ack("consumer", &outstanding.token.unwrap()).unwrap().lag,
            27
        );
        assert_latest(&mut c, &inherited, 24);
        let head = c.pin("main", None).unwrap();
        assert_latest(&mut c, &head, 32);
        assert_eq!(
            c.audit(&head, 0, PageLimits::default())
                .unwrap()
                .transactions,
            32
        );
        detached.stop();
    }
}
