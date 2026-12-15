//! Public checks for frame-authenticated tier point reads.
use crate::support::*;
use qoredb::service::{TierOptions, TierReadStatus, TierStatus};
use qoredb::{Conflict, Cut, TierReadMode};

const ROWS: usize = 4;

fn serve(
    root: &Path,
    socket: &Path,
    tier: &Path,
    mode: TierReadMode,
    hot_rows: u64,
    paused: bool,
) -> Running {
    let db = Store::open_bound(root, StoreOptions::default(), Some(tier))
        .unwrap()
        .with_tier_reads(mode)
        .unwrap();
    let server = Server::bind_with_tier(
        db,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions {
            mode: MaintenanceMode::Eager,
            rows: 2,
            interval_ms: 1,
        },
        Some(PartitionOptions {
            rows: ROWS,
            hot_rows,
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

fn drained(c: &mut Client, through: u64) -> TierStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier().unwrap();
        if !state.pending && state.info.through == through {
            wait_maintenance(c, WAIT, |m| m.text.is_some_and(|v| v.complete));
            return state;
        }
        assert!(Instant::now() < deadline, "movement stalled at {state:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn caught_up(c: &mut Client, through: u64) -> TierReadStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_reads().unwrap();
        if !state.pending && state.info.external_through == through && state.info.through == through
        {
            wait_maintenance(c, WAIT, |m| m.text.is_some_and(|v| v.complete));
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "proofs stalled: external={} through={} pending={}",
            state.info.external_through,
            state.info.through,
            state.pending
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn proof_bytes(ranges: u64, transactions: u64) -> u64 {
    40 * ranges + 36 * transactions
}

fn external(state: &TierReadStatus, through: u64, ranges: u64) {
    assert_eq!(
        (state.info.external_through, state.info.external_ranges),
        (through, ranges)
    );
}

fn no_build(state: &TierReadStatus) {
    assert!(!state.pending);
    assert_eq!((state.info.through, state.info.ranges), (0, 0));
    assert_eq!(state.info.proof_bytes, 0);
    assert_eq!(
        (
            state.built_ranges,
            state.built_transactions,
            state.backfill_bytes
        ),
        (0, 0, 0)
    );
}

fn proven(state: &TierReadStatus, ranges: u64, transactions: u64) {
    assert_eq!(
        state.info.proof_bytes,
        proof_bytes(ranges, transactions),
        "each proof is 40 + 36 bytes per transaction"
    );
    assert_eq!(
        (state.built_ranges, state.built_transactions),
        (ranges, transactions)
    );
    assert!(state.max_writer_us <= state.writer_us);
}

fn read_whole(c: &mut Client, cut: &BranchCut, key: &str, selector: Selector) -> BranchVersion {
    let before = c.tier_reads().unwrap();
    let version = point(c, cut, key, selector).unwrap();
    let after = c.tier_reads().unwrap();
    assert_eq!(after.whole_reads - before.whole_reads, 1);
    assert_eq!(after.frame_reads, before.frame_reads);
    version
}

/// Read through a proven frame and return the bytes it fetched.
fn read_frame(
    c: &mut Client,
    cut: &BranchCut,
    key: &str,
    selector: Selector,
) -> (BranchVersion, u64) {
    let before = c.tier_reads().unwrap();
    let version = point(c, cut, key, selector).unwrap();
    let after = c.tier_reads().unwrap();
    assert_eq!(after.frame_reads - before.frame_reads, 1);
    assert_eq!(after.whole_reads, before.whole_reads);
    (version, after.frame_bytes - before.frame_bytes)
}

#[test]
fn whole_mode_serves_points_from_whole_objects_and_never_builds_proofs() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    seed(&root, 16);
    let mut server = serve(&root, &socket, &objects, TierReadMode::Whole, 0, false);
    let mut c = server.client();
    let t = drained(&mut c, 16);
    let state = c.tier_reads().unwrap();
    assert!(matches!(state.mode, TierReadMode::Whole));
    assert_eq!(
        (state.info.store_id, state.info.head),
        (t.info.store_id, 16)
    );
    external(&state, 16, 4);
    no_build(&state);
    assert!(!state.pending);

    let cut = c.pin("main", None).unwrap();
    let newest = read_whole(&mut c, &cut, &entity(0), Selector::Latest);
    assert_eq!(
        newest.version.operation.payload(),
        Some(payload(10).as_str())
    );
    let exact = read_whole(
        &mut c,
        &cut,
        &entity(0),
        Selector::Exact(VersionId {
            transaction: 1,
            ordinal: 0,
        }),
    );
    assert_eq!(exact.version.operation.payload(), Some(payload(0).as_str()));
    let timed = read_whole(&mut c, &cut, &entity(0), Selector::EventTime(10));
    assert_eq!(timed.version.id, newest.version.id);
    let oldest = read_whole(&mut c, &cut, &entity(0), Selector::Oldest);
    assert_eq!(oldest.version.id, exact.version.id);

    // The tier's object counters charge this path too.
    let before = c.tier().unwrap();
    read_whole(&mut c, &cut, &entity(7), Selector::Latest);
    let after = c.tier().unwrap();
    assert!(after.object_reads - before.object_reads >= 1);
    assert!(after.object_read_bytes - before.object_read_bytes > 0);
    server.stop();

    let store = Store::open_bound(&root, StoreOptions::default(), Some(&objects))
        .unwrap()
        .with_tier_reads(TierReadMode::Whole)
        .unwrap();
    let info = store.frame_index().unwrap();
    assert_eq!((info.store_id, info.head), (state.info.store_id, 16));
    assert_eq!((info.external_through, info.external_ranges), (16, 4));
    assert_eq!(info.proof_bytes, 0);
}

#[test]
fn frame_mode_backfills_earlier_debt_and_paused_restarts_keep_using_known_proofs() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    seed(&root, 16);
    let mut server = serve(&root, &socket, &objects, TierReadMode::Whole, 0, false);
    let mut c = server.client();
    drained(&mut c, 16);
    let cut = c.pin("main", None).unwrap();
    let before = c.tier().unwrap();
    let whole = read_whole(&mut c, &cut, &entity(5), Selector::Latest);
    assert_eq!(
        whole.version.operation.payload(),
        Some(payload(15).as_str())
    );
    let after = c.tier().unwrap();
    let whole_bytes = after.object_read_bytes - before.object_read_bytes;
    assert!(whole_bytes > 0);
    assert_eq!(c.tier_reads().unwrap().frame_bytes, 0);
    server.stop();

    // Paused with no proofs: the full whole-object control serves the point.
    let mut server = serve(&root, &socket, &objects, TierReadMode::Frame, 0, true);
    let mut c = server.client();
    let state = c.tier_reads().unwrap();
    assert!(matches!(state.mode, TierReadMode::Frame));
    external(&state, 16, 4);
    no_build(&state);
    let cut = c.pin("main", None).unwrap();
    let control = read_whole(&mut c, &cut, &entity(5), Selector::Latest);
    assert_eq!(control.version, whole.version);
    server.stop();

    // Unpaused: backfill every pre-existing external range, first immediately.
    let mut server = serve(&root, &socket, &objects, TierReadMode::Frame, 0, false);
    let mut c = server.client();
    let state = caught_up(&mut c, 16);
    assert_eq!((state.info.head, state.info.through), (16, 16));
    external(&state, 16, 4);
    proven(&state, 4, 16);
    assert_eq!(state.backfill_bytes, c.tier().unwrap().info.file_bytes);
    let cut = c.pin("main", None).unwrap();
    let tier_before = c.tier().unwrap();
    let (framed, frame_bytes) = read_frame(&mut c, &cut, &entity(5), Selector::Latest);
    assert_eq!(framed.version, whole.version);
    assert!(frame_bytes > 0);
    assert!(
        frame_bytes < whole_bytes,
        "frame read {frame_bytes} must beat whole object {whole_bytes}"
    );
    // The tier's object counters charge the frame path.
    let tier_after = c.tier().unwrap();
    assert!(tier_after.object_reads - tier_before.object_reads >= 1);
    assert!(tier_after.object_read_bytes - tier_before.object_read_bytes >= frame_bytes);
    server.stop();

    // Paused again: existing proofs are honoured, nothing is built.
    let mut server = serve(&root, &socket, &objects, TierReadMode::Frame, 0, true);
    let mut c = server.client();
    let state = c.tier_reads().unwrap();
    assert_eq!(
        (
            state.info.through,
            state.info.ranges,
            state.info.proof_bytes
        ),
        (16, 4, proof_bytes(4, 16))
    );
    assert_eq!((state.built_ranges, state.backfill_bytes), (0, 0));
    let cut = c.pin("main", None).unwrap();
    let (reused, _) = read_frame(&mut c, &cut, &entity(5), Selector::Latest);
    assert_eq!(reused.version, whole.version);
    server.stop();

    let store = Store::open_bound(&root, StoreOptions::default(), Some(&objects))
        .unwrap()
        .with_tier_reads(TierReadMode::Frame)
        .unwrap();
    let info = store.frame_index().unwrap();
    assert_eq!(
        (info.through, info.ranges, info.proof_bytes),
        (16, 4, proof_bytes(4, 16))
    );
    assert_eq!((info.external_through, info.external_ranges), (16, 4));
}

#[test]
fn frame_mode_proves_new_ranges_and_serves_branch_points_and_guarded_retries() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    seed(&root, 8);
    let mut server = serve(&root, &socket, &objects, TierReadMode::Frame, 0, false);
    let mut c = server.client();
    for i in 8..12 {
        commit(&mut c, i);
    }
    let state = caught_up(&mut c, 12);
    external(&state, 12, 3);
    proven(&state, 3, 12);

    let early = c.pin("main", None).unwrap();
    c.fork("draft", &early).unwrap();
    let draft = c.pin("draft", None).unwrap();
    let (newest, _) = read_frame(&mut c, &draft, &entity(0), Selector::Latest);
    let (oldest, _) = read_frame(&mut c, &draft, &entity(0), Selector::Oldest);
    assert_eq!(
        oldest.version.operation.payload(),
        Some(payload(0).as_str())
    );
    let (timed, _) = read_frame(&mut c, &draft, &entity(0), Selector::EventTime(0));
    assert_eq!(timed.version.id, oldest.version.id);
    let (exact, _) = read_frame(
        &mut c,
        &draft,
        &entity(3),
        Selector::Exact(VersionId {
            transaction: 4,
            ordinal: 0,
        }),
    );
    assert_eq!(exact.version.operation.payload(), Some(payload(3).as_str()));

    let edit = TransactionRequest {
        request_id: "draft-1".into(),
        conditions: vec![Condition::Version {
            entity: entity(0),
            version: newest.version.id,
        }],
        mutations: vec![put(&entity(0), "draft edit", 70)],
    };
    let changed = c.branch_transact(&draft, &edit).unwrap();
    assert_eq!(changed.branch, "draft");
    assert_eq!(changed.outcome.status, TransactionStatus::Committed);
    assert_eq!(changed.outcome.sequence, Some(13));
    let edited = c.pin("draft", None).unwrap();
    let local = point(&mut c, &edited, &entity(0), Selector::Latest).unwrap();
    assert_eq!(local.version.operation.payload(), Some("draft edit"));
    assert_eq!(local.origin, "draft");
    assert_eq!(local.predecessor_origin.as_deref(), Some("main"));

    // A guarded dependency read from an external frame, then retried by identity.
    let base = c.pin("main", None).unwrap();
    let (observed, _) = read_frame(&mut c, &base, &entity(9), Selector::Latest);
    assert_eq!(
        observed.version.id,
        VersionId {
            transaction: 10,
            ordinal: 0
        }
    );
    let mut tx = c.begin_transaction("guarded").unwrap();
    tx.require(Condition::Version {
        entity: entity(9),
        version: observed.version.id,
    })
    .unwrap();
    tx.write(put(&entity(9), "guarded value", 80)).unwrap();
    let plan = tx.prepare().unwrap();
    c.commit(&request("unrelated", put(&entity(2), "moved", 90)))
        .unwrap();
    let outcome = plan.commit(&mut c).unwrap();
    assert_eq!(outcome.status, TransactionStatus::Committed);
    assert_eq!(outcome.sequence, Some(14));
    commit(&mut c, 14);
    commit(&mut c, 15);
    caught_up(&mut c, 16);
    let reads = c.tier_reads().unwrap();
    assert_eq!(plan.commit(&mut c).unwrap(), outcome);
    assert_eq!(c.outcome("guarded").unwrap(), Some(outcome));
    let retries = c.tier_reads().unwrap();
    assert_eq!(retries.frame_reads - reads.frame_reads, 2);
    assert_eq!(retries.whole_reads, reads.whole_reads);

    let stale = TransactionRequest {
        request_id: "stale".into(),
        conditions: vec![Condition::Version {
            entity: entity(9),
            version: observed.version.id,
        }],
        mutations: vec![put(&entity(9), "stale value", 95)],
    };
    let base = Cut {
        store_id: base.store_id,
        sequence: base.sequence,
    };
    let refused = c.transact(base, &stale).unwrap();
    assert_eq!(refused.status, TransactionStatus::Conflict);
    assert_eq!(refused.sequence, None);
    assert!(matches!(
        refused.conflict,
        Some(Conflict::Condition { index: 0 })
    ));
    assert_eq!(c.outcome("stale").unwrap(), Some(refused));
    server.stop();
}

#[test]
fn frame_mode_keeps_co_written_frames_and_checks_search_answers() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    seed(&root, 8);
    let mut server = serve(&root, &socket, &objects, TierReadMode::Frame, 0, false);
    let mut c = server.client();
    for i in 8..11 {
        commit(&mut c, i);
    }
    let co = CommitRequest {
        request_id: "co".into(),
        mutations: vec![
            put(&entity(4), "co-first", 40),
            put(&entity(5), "co-second", 41),
        ],
    };
    let receipt = c.commit(&co).unwrap();
    assert_eq!((receipt.sequence, receipt.events), (12, 2));
    caught_up(&mut c, 12);

    let cut = c.pin("main", None).unwrap();
    for (ordinal, text) in [(0, "co-first"), (1, "co-second")] {
        let (version, bytes) = read_frame(
            &mut c,
            &cut,
            &entity(4 + usize::from(ordinal)),
            Selector::Exact(VersionId {
                transaction: 12,
                ordinal,
            }),
        );
        assert_eq!(version.version.operation.payload(), Some(text));
        assert!(bytes > 0, "each proof-backed point pays frame bytes");
    }
    let (newest, _) = read_frame(&mut c, &cut, &entity(5), Selector::Latest);
    assert_eq!(newest.version.id.ordinal, 1);
    assert_eq!(newest.version.operation.payload(), Some("co-second"));

    // One transaction's two versions stay together in one decoded frame.
    let before_feed = c.tier_reads().unwrap();
    let page = c.feed(&cut, 11, PageLimits::default()).unwrap();
    let after_feed = c.tier_reads().unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(
        page.items[0]
            .events
            .iter()
            .map(|e| e.version.operation.payload().unwrap())
            .collect::<Vec<_>>(),
        ["co-first", "co-second"]
    );
    assert!(after_feed.whole_reads > before_feed.whole_reads);
    assert_eq!(after_feed.frame_reads, before_feed.frame_reads);

    let prior = c.tier_reads().unwrap();
    let hits = c
        .search(
            &cut,
            "amber",
            &SearchOptions {
                selector: SearchSelector::All,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(hits.path, SearchPath::Index);
    let indexed = c.tier_reads().unwrap();
    assert!(indexed.frame_reads > prior.frame_reads);
    assert_eq!(indexed.whole_reads, prior.whole_reads);
    assert_same_answer(&mut c, &cut, "amber", SearchSelector::All, 12);
    assert!(c.tier_reads().unwrap().whole_reads > indexed.whole_reads);
    assert_eq!(c.tier_reads().unwrap().info.proof_bytes, proof_bytes(3, 12));
    server.stop();
}
