//! Coded protection, retries, branch pins and a degraded bind for one plan.
//!
//! Two sealed ranges keep their planned records while later writes grow the
//! coded tier. The same history must still answer exactly through a repeated
//! request id, a private branch and a bind that lost one coded pair.
use super::*;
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

fn serve_code(
    root: &Path,
    mode: FramePacking,
    paused: bool,
    reads: TierReadMode,
) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = Store::open_without_full_repair_code(
        root.join("db"),
        StoreOptions::default(),
        &root.join("code"),
    )
    .unwrap()
    .with_tier_reads(reads)
    .unwrap();
    let partition = (!paused).then_some(PartitionOptions {
        rows: WIDTH,
        hot_rows: WIDTH as u64,
        interval_ms: 1,
    });
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        partition,
        TierOptions {
            interval_ms: 1,
            paused,
        },
    )?;
    let server = if paused {
        server
    } else {
        server.with_compact_sealing()?.with_frame_packing(mode)?
    };
    Ok(Running::spawn(server, &socket))
}

fn wait_code(c: &mut Client, through: u64) {
    wait_for(
        "coded coverage",
        || c.tier_code().unwrap(),
        |s| s.external_through == through,
    );
}

/// Seed three versions and eight coded slots.
fn sample(payloads: &[String]) -> tempfile::TempDir {
    let dir = temp();
    let root = dir.path();
    {
        let mut store = Store::create(root.join("db"), StoreOptions::default()).unwrap();
        for (i, payload) in payloads.iter().take(WIDTH).enumerate() {
            write_store(&mut store, KEY, payload, i as i64 + 1);
        }
    }
    for index in 0..8 {
        fs::create_dir_all(member(root, index)).unwrap();
    }
    dir
}

/// Nine versions: two admissible chains, one broken link and a filler tail.
fn sequence() -> Vec<String> {
    let mut payloads = versions();
    let anchor = payloads[2].clone();
    payloads.push(tail_edited(&anchor, 304, 16));
    payloads.push(format!("plantoken {}", noise(305, LEN)));
    payloads.push(tail_edited(&payloads[4], 306, 16));
    for seed in 307..=309 {
        payloads.push(format!("plantoken {}", noise(seed, LEN)));
    }
    payloads
}

#[test]
fn planned_history_keeps_coded_snapshots_retries_and_degraded_binds() {
    let payloads = sequence();
    assert_eq!(payloads.len(), 3 * WIDTH);
    let dir = sample(&payloads);
    let root = dir.path();
    let mut server = serve_code(root, FramePacking::Planned, false, TierReadMode::Frame).unwrap();
    let mut c = server.client();
    hit_middle(&mut c, HITS);

    // The first three positions seal while the writes after them stay hot.
    let mut receipts = Vec::new();
    for p in WIDTH + 1..=2 * WIDTH {
        receipts.push(write(
            &mut c,
            &format!("v{p}"),
            KEY,
            &payloads[p - 1],
            p as i64,
        ));
    }
    wait_through(&mut c, WIDTH as u64);
    wait_code(&mut c, WIDTH as u64);
    wait_proofs(&mut c, WIDTH as u64);
    let first = c.tier_code().unwrap();
    assert!(first.enabled);
    assert_eq!((first.shards, first.available_mask), (4, 255));
    assert_eq!(first.external_through, WIDTH as u64);
    let one = c.packing_plan().unwrap();
    assert!(matches!(one.mode, FramePacking::Planned));
    assert_eq!((one.batches, one.transactions), (1, WIDTH as u64));
    assert_eq!((one.candidates, one.selected), (2, 1));
    assert_eq!(one.selected, c.packing().unwrap().temporal);
    assert_eq!(one.saved_bytes, one.optimal_saved_bytes);
    assert_eq!(one.saved_bytes, one.greedy_saved_bytes);

    // A second range seals behind the first without touching its decision.
    for p in 2 * WIDTH + 1..=3 * WIDTH {
        write(&mut c, &format!("v{p}"), KEY, &payloads[p - 1], p as i64);
    }
    wait_through(&mut c, 2 * WIDTH as u64);
    wait_code(&mut c, 2 * WIDTH as u64);
    wait_proofs(&mut c, 2 * WIDTH as u64);
    let second = c.tier_code().unwrap();
    assert_eq!(second.available_mask, first.available_mask);
    assert_eq!((second.enabled, second.shards), (true, first.shards));
    assert!(second.external_ranges > first.external_ranges);
    assert!(second.external_bytes > first.external_bytes);
    assert!(second.created > first.created);
    assert!(second.written_bytes > first.written_bytes);
    let two = c.packing_plan().unwrap();
    assert_eq!((two.batches, two.transactions), (2, 2 * WIDTH as u64));
    assert_eq!((two.candidates, two.selected), (3, 2));
    assert!(two.saved_bytes > one.saved_bytes);
    assert_eq!(two.saved_bytes, two.optimal_saved_bytes);
    assert_eq!(two.greedy_saved_bytes, two.optimal_saved_bytes);
    assert!(two.saved_bytes * 8 >= two.optimal_saved_bytes * 7);
    assert_eq!(two.independent_bytes, two.output_bytes + two.saved_bytes);
    assert_eq!(two.selected, c.packing().unwrap().temporal);
    assert_eq!(two.output_bytes, c.packing().unwrap().output_bytes);
    assert_eq!(two.output_bytes, c.compaction().unwrap().output_bytes);

    // A repeated request id returns the same receipt and re-plans nothing.
    let head_before = c.packing().unwrap();
    let retried = write(&mut c, "v5", KEY, &payloads[4], 5);
    assert_eq!(retried, receipts[1]);
    let stats = c.commit_stats().unwrap();
    assert_eq!(
        (stats.replays, stats.positions),
        (1, 2 * WIDTH as u64),
        "one replayed submission, six positions published since the bind"
    );
    assert_eq!(c.packing().unwrap(), head_before);
    assert_eq!(c.packing_plan().unwrap(), two);

    // A branch forked after sealing keeps private edits and no planned ancestor.
    let head = c.pin("main", None).unwrap();
    c.fork("plan-branch", &head).unwrap();
    let branch = c.pin("plan-branch", None).unwrap();
    let edit = TransactionRequest {
        request_id: "branch-edit".into(),
        conditions: vec![],
        mutations: vec![put(KEY, &noise(320, 256), 90)],
    };
    let changed = c.branch_transact(&branch, &edit).unwrap();
    assert_eq!(changed.outcome.status, TransactionStatus::Committed);
    let local = c.pin("plan-branch", None).unwrap();
    let value = point(&mut c, &local, KEY, Selector::Latest).expect("branch edit");
    assert_eq!(
        value.version.operation.payload(),
        Some(noise(320, 256).as_str())
    );
    assert_eq!(value.origin, "plan-branch");
    assert_history(&mut c, &head, KEY, &payloads);
    let after = c.packing_plan().unwrap();
    assert_eq!(
        (after.batches, after.transactions),
        (two.batches, two.transactions)
    );
    assert_eq!(
        (after.candidates, after.selected),
        (two.candidates, two.selected)
    );
    assert_eq!(after.saved_bytes, two.saved_bytes);
    server.stop();

    // One lost coded pair still reconstructs every planned record exactly.
    hide_pair(root, 0, true);
    let mut degraded = serve_code(root, FramePacking::Off, true, TierReadMode::Frame).unwrap();
    let mut d = degraded.client();
    assert_eq!(d.tier_code().unwrap().available_mask, !0b11u8);
    let status = d.packing().unwrap();
    assert!(status.packed_layout);
    assert!(matches!(status.mode, FramePacking::Off));
    assert_eq!(
        (status.head, status.through),
        (3 * WIDTH as u64, 2 * WIDTH as u64)
    );
    assert_plan_zero(&d.packing_plan().unwrap());
    let feed = d.feed(&head, 0, PageLimits::default()).unwrap();
    assert_eq!(feed.items.len(), 3 * WIDTH);
    assert_eq!(
        d.audit(&head, 0, PageLimits::default())
            .unwrap()
            .transactions,
        3 * WIDTH
    );
    assert_history(&mut d, &head, KEY, &payloads);
    assert_eq!(
        d.packing_plan().unwrap().observations,
        0,
        "demand is only recorded by adaptive packing"
    );
    degraded.stop();
    hide_pair(root, 0, false);
}
