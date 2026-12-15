//! Continuity checks for opt-in (4,2) coded external ranges on the ordinary store.
//!
//! Eight real slots form four adjacent pairs; each sealed range assigns one
//! half-length piece per pair, so any two surviving pairs reconstruct it.
//! These tests own the service boundaries: compact sealing, placement, frame
//! and Auto reads with backfill and reopen, degraded paused binds with hot
//! writes, group repair, and portable backup and restore.
use crate::support::*;
use qoredb::TierReadMode;
use qoredb::service::{TierOptions, TierReadStatus};

#[path = "code/backup.rs"]
mod backup;
#[path = "code/repair.rs"]
mod repair;

const ROWS: usize = 4;

fn member(root: &Path, index: usize) -> PathBuf {
    root.join(format!("code/slot-{index}"))
}

/// A seeded store plus its eight real slot directories.
fn sample(positions: usize) -> tempfile::TempDir {
    let temp = temp();
    let root = temp.path();
    seed(&root.join("db"), positions);
    for index in 0..8 {
        fs::create_dir_all(member(root, index)).unwrap();
    }
    temp
}

fn open(root: &Path) -> Store {
    Store::open_without_full_repair_code(
        root.join("db"),
        StoreOptions::default(),
        &root.join("code"),
    )
    .unwrap()
}

fn serve(root: &Path, paused: bool, mode: TierReadMode, compact: bool) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = open(root).with_tier_reads(mode).unwrap();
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
    let server = if compact {
        server.with_compact_sealing()?
    } else {
        server
    };
    Ok(Running::spawn(server, &socket))
}

fn ready(c: &mut Client, through: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_code().unwrap();
        if state.external_through == through {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "coded sealing stalled at {} with head {}",
            state.external_through,
            state.head
        );
        thread::sleep(Duration::from_millis(4));
    }
}

fn proofs(c: &mut Client, external: u64, through: u64) -> TierReadStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_reads().unwrap();
        if state.info.external_through == external && state.info.through == through {
            return state;
        }
        assert!(Instant::now() < deadline, "frame proof build stalled");
        thread::sleep(Duration::from_millis(4));
    }
}

fn healthy(c: &mut Client, through: u64) {
    let state = c.tier_code().unwrap();
    assert!(state.enabled);
    assert_eq!(state.shards, 4);
    assert_eq!(state.available_mask, 255);
    assert_eq!(state.external_through, through);
    assert_eq!(state.external_ranges, through / (ROWS as u64));
    assert_eq!((state.missing, state.invalid_lengths), (0, 0));
    assert_eq!(state.pair_rejections, 0);
    assert_eq!(state.created, 4 * state.external_ranges);
    assert_eq!(state.written_bytes, state.readback_bytes);
    assert!(state.written_bytes >= 2 * state.external_bytes);
    assert_eq!(state.slot_read_bytes.len(), 8);
}

fn move_members(root: &Path, mask: u8, hide: bool) {
    for index in 0..8 {
        if mask & (1 << index) != 0 {
            let from = member(root, index);
            let to = root.join(format!("offline-{index}"));
            if hide {
                fs::rename(from, to).unwrap();
            } else {
                fs::rename(to, from).unwrap();
            }
        }
    }
}

fn assert_history(c: &mut Client, pin: &BranchCut, positions: usize) {
    let page = c.feed(pin, 0, PageLimits::default()).unwrap();
    assert_eq!(page.items.len(), positions);
    for (index, transaction) in page.items.iter().enumerate() {
        assert_eq!(transaction.sequence, index as u64 + 1);
        assert_eq!(
            transaction.events[0].version.operation.payload(),
            Some(payload(index).as_str())
        );
    }
    let audit = c.audit(pin, 0, PageLimits::default()).unwrap();
    assert_eq!((audit.transactions, audit.events), (positions, positions));
}

#[test]
fn compact_coded_ranges_keep_pins_search_delivery_retries_and_proofs() {
    for mode in [TierReadMode::Frame, TierReadMode::Auto] {
        let dir = sample(24);
        let root = dir.path();
        let (db, socket) = (root.join("db"), root.join("db.sock"));
        Store::open(&db, StoreOptions::default())
            .unwrap()
            .index_text(None)
            .unwrap();

        let mut original = Running::legacy(&socket, &db, Legacy::Bind);
        let mut reader = original.client();
        let seeded = reader.info().unwrap();
        let cut = reader.pin("main", None).unwrap();
        reader.fork("draft", &cut).unwrap();
        let inherited = reader.pin("draft", None).unwrap();
        reader.subscribe("consumer", 0).unwrap();
        let limits = PageLimits {
            rows: 5,
            ..Default::default()
        };
        let outstanding = reader.poll("consumer", limits, 0).unwrap();
        let before = reader.feed(&cut, 0, limits).unwrap();
        let before_rows = before.items.len();
        let audited = reader.audit(&cut, 0, PageLimits::default()).unwrap();
        let retried = reader.commit(&request("w4", mutation(4))).unwrap();
        original.stop();

        let mut server = serve(root, false, mode, true).unwrap();
        let mut c = server.client();
        ready(&mut c, 24);
        healthy(&mut c, 24);
        let totals = c.compaction().unwrap();
        assert!(totals.enabled && totals.compact_layout);
        assert_eq!(
            (totals.batches, totals.transactions, totals.compacted),
            (6, 24, 24)
        );
        assert_eq!(totals.input_bytes, seeded.stored_frame_bytes);
        assert_eq!(totals.output_bytes, c.info().unwrap().stored_frame_bytes);
        assert_eq!(totals.saved_bytes, totals.input_bytes - totals.output_bytes);
        assert_eq!(c.partitions().unwrap().moved_bytes, totals.output_bytes);
        // Each coded range object is the compact range plus its 80 + 16 byte header.
        assert_eq!(
            c.tier_code().unwrap().external_bytes,
            totals.output_bytes + 6 * (80 + 16)
        );

        // Pending delivery, the feed page, a pinned branch and search survive.
        assert_eq!(c.poll("consumer", limits, 0).unwrap(), outstanding);
        let page = c.feed(&cut, 0, limits).unwrap();
        assert_eq!(
            (page.items, page.next, page.decoded_bytes),
            (before.items, before.next, before.decoded_bytes)
        );
        assert_latest(&mut c, &inherited, 24);
        assert_same_answer(&mut c, &cut, "amber", SearchSelector::All, 24);
        // The same request identity answers exactly from the coded tier.
        assert_eq!(c.commit(&request("w4", mutation(4))).unwrap(), retried);
        assert_eq!(
            c.outcome("w4").unwrap().unwrap().status,
            TransactionStatus::Committed
        );

        for index in 24..32 {
            commit(&mut c, index);
        }
        ready(&mut c, 32);
        healthy(&mut c, 32);
        assert_eq!(
            c.audit(&cut, 0, PageLimits::default()).unwrap().events,
            audited.events
        );
        assert_latest(&mut c, &inherited, 24);

        match mode {
            TierReadMode::Frame => {
                let proven = proofs(&mut c, 32, 32);
                assert!(!proven.pending);
                assert_eq!((proven.info.through, proven.info.ranges), (32, 8));
                assert!(proven.info.proof_bytes > 0);
            }
            TierReadMode::Auto => {
                let catalog = c.tier_reads().unwrap();
                assert!(!catalog.pending);
                assert_eq!((catalog.info.through, catalog.info.proof_bytes), (0, 0));
            }
            TierReadMode::Whole => unreachable!(),
        }

        // A reconstructing read of a range sealed only after growth.
        let head = c.pin("main", None).unwrap();
        let selector = Selector::Exact(VersionId {
            transaction: 30,
            ordinal: 0,
        });
        let unread = c.tier_code().unwrap();
        let before_reads = c.tier_reads().unwrap();
        let before_cache = c.tier_cache().unwrap();
        let exact = point(&mut c, &head, &entity(9), selector).unwrap();
        assert_eq!(
            exact.version.operation.payload(),
            Some(payload(29).as_str())
        );
        let read = c.tier_code().unwrap();
        assert!(read.shard_reads > unread.shard_reads);
        assert!(read.verified_reads > unread.verified_reads);
        assert!(read.read_bytes > unread.read_bytes);
        assert_eq!(
            (read.pair_rejections, read.missing),
            (unread.pair_rejections, unread.missing)
        );
        let again = point(&mut c, &head, &entity(9), selector).unwrap();
        assert_eq!(again, exact);
        let after_reads = c.tier_reads().unwrap();
        match mode {
            TierReadMode::Frame => {
                assert_eq!(after_reads.frame_reads, before_reads.frame_reads + 2);
                assert_eq!(after_reads.whole_reads, before_reads.whole_reads);
            }
            TierReadMode::Auto => {
                // Each point paid one tier read; the second reused a learned record.
                assert_eq!(
                    after_reads.frame_reads - before_reads.frame_reads + after_reads.whole_reads
                        - before_reads.whole_reads,
                    2
                );
                assert!(c.tier_cache().unwrap().hits > before_cache.hits);
            }
            TierReadMode::Whole => unreachable!(),
        }
        server.stop();

        // Reopening paused proves nothing new and changes nothing old.
        let mut paused = serve(root, true, mode, false).unwrap();
        let mut c = paused.client();
        let state = c.tier_code().unwrap();
        assert_eq!((state.head, state.external_through), (32, 32));
        assert_eq!(state.available_mask, 255);
        assert_eq!((state.created, state.written_bytes), (0, 0));
        assert_eq!(c.poll("consumer", limits, 0).unwrap(), outstanding);
        assert_eq!(c.feed(&cut, 0, limits).unwrap().items.len(), before_rows);
        assert_latest(&mut c, &inherited, 24);
        assert_eq!(
            c.audit(&cut, 0, PageLimits::default()).unwrap().events,
            audited.events
        );
        assert_eq!(c.commit(&request("w4", mutation(4))).unwrap().sequence, 5);
        let served = point(&mut c, &head, &entity(9), selector).unwrap();
        assert_eq!(served, exact);
        paused.stop();
    }
}

#[test]
fn frame_proofs_backfill_a_pre_sealed_coded_history_once() {
    let dir = sample(32);
    let root = dir.path();
    // Seal without proofs: that leaves exactly one frame-index backfill pass.
    let mut whole = serve(root, false, TierReadMode::Whole, true).unwrap();
    let mut c = whole.client();
    ready(&mut c, 32);
    healthy(&mut c, 32);
    assert_eq!(c.tier_reads().unwrap().info.through, 0);
    let cut = c.pin("main", None).unwrap();
    let before = c.tier_code().unwrap();
    let whole_read = point(&mut c, &cut, &entity(3), Selector::Latest).unwrap();
    let after = c.tier_code().unwrap();
    assert!(after.verified_reads > before.verified_reads);
    assert_eq!(c.tier_reads().unwrap().frame_reads, 0);
    whole.stop();

    // Reopen in Frame mode: one bounded pass proves the whole sealed history.
    let mut framed = serve(root, false, TierReadMode::Frame, false).unwrap();
    let mut c = framed.client();
    let proven = proofs(&mut c, 32, 32);
    assert_eq!((proven.info.through, proven.info.ranges), (32, 8));
    assert_eq!(proven.built_ranges, 8);
    assert_eq!(proven.backfill_bytes, c.tier_code().unwrap().external_bytes);
    let base = c.tier_reads().unwrap();
    let cut = c.pin("main", None).unwrap();
    let read = point(&mut c, &cut, &entity(3), Selector::Latest).unwrap();
    assert_eq!(read, whole_read);
    let frame_state = c.tier_reads().unwrap();
    assert_eq!(frame_state.frame_reads, base.frame_reads + 1);
    assert_eq!(frame_state.whole_reads, base.whole_reads);
    framed.stop();
}

#[test]
fn paired_code_outages_bind_paused_serve_hot_writes_and_refuse_a_third_pair() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code, socket) = (root.join("db"), root.join("code"), root.join("db.sock"));
    let mut server = serve(root, false, TierReadMode::Frame, false).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    healthy(&mut c, 32);
    let pin = c.pin("main", None).unwrap();
    c.fork("private", &pin).unwrap();
    let fork = c.pin("private", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let delivery = c.poll("consumer", PageLimits::default(), 0).unwrap();
    let retried = c.commit(&request("w2", mutation(2))).unwrap();
    server.stop();

    let mut written = 32;
    for first in 0..4u8 {
        for second in first + 1..4u8 {
            let unavailable = (3 << (2 * first)) | (3 << (2 * second));
            move_members(root, unavailable, true);
            // Two whole pairs gone: an active sealer is refused, a paused bind serves.
            assert!(serve(root, false, TierReadMode::Frame, false).is_err());
            assert!(!socket.exists());
            let mut degraded = serve(root, true, TierReadMode::Frame, false).unwrap();
            let mut c = degraded.client();
            let state = c.tier_code().unwrap();
            assert_eq!(state.available_mask, !unavailable);
            assert_eq!(state.shards, 4);
            assert_eq!((state.head, state.external_through), (written as u64, 32));
            assert_eq!((state.created, state.written_bytes), (0, 0));
            assert_history(&mut c, &pin, 32);
            assert_latest(&mut c, &fork, 32);
            assert_eq!(
                c.poll("consumer", PageLimits::default(), 0).unwrap(),
                delivery
            );
            assert_eq!(c.commit(&request("w2", mutation(2))).unwrap(), retried);
            // Hot writes publish while placement and sealing stay paused.
            assert_eq!(commit(&mut c, written).sequence, written as u64 + 1);
            written += 1;
            let state = c.tier_code().unwrap();
            assert_eq!((state.head, state.external_through), (written as u64, 32));
            degraded.stop();
            move_members(root, unavailable, false);
        }
    }

    // A third affected pair refuses every writable open.
    let third = 0b0000_1111 | 0b0001_0000;
    move_members(root, third, true);
    assert!(Store::open_without_full_repair_code(&db, StoreOptions::default(), &code).is_err());
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    assert!(!socket.exists());
    move_members(root, third, false);

    let mut resumed = serve(root, true, TierReadMode::Whole, false).unwrap();
    let mut c = resumed.client();
    assert_eq!(c.ack("consumer", &delivery.token.unwrap()).unwrap().lag, 6);
    let head = c.pin("main", None).unwrap();
    assert_latest(&mut c, &head, written);
    assert_eq!(
        c.audit(&head, 0, PageLimits::default())
            .unwrap()
            .transactions,
        written
    );
    assert_history(&mut c, &pin, 32);
    resumed.stop();
}
