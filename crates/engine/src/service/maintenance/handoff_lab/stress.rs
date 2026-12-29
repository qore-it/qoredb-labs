//! A single forced overtaking at a measured decoded-byte boundary.
use super::*;
use crate::{CommitRequest, Mutation, Operation, backup};
use documents::{Shape, TERM, large, verify_rank};
use sha2::{Digest, Sha256};
use std::path::Path;

mod documents;
mod reuse;
mod traffic;

const HALF: usize = MAX_FRAME_BYTES / 2;
const PROTOCOL: &[u8] = include_bytes!("../../../../../../docs/research/handoff-cost-protocol.md");

#[derive(Serialize)]
struct Arm {
    shape: Shape,
    delta: i8,
    refresh: bool,
    payload_bytes: [usize; 2],
    decoded: [usize; 2],
    event: Event,
    writer_us: u64,
    signal_ns: u64,
    intervening_ns: u64,
    acks: Vec<traffic::Ack>,
    observed_through: u64,
    observed_postings: u64,
    limited: &'static str,
    final_head: u64,
    final_events: u64,
    final_payload_bytes: u64,
}

fn one(id: &str, payload: String) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: id.into(),
            event_time: Some(1),
            operation: Operation::Put { payload },
        }],
    }
}

fn seed() -> CommitRequest {
    one("prefix", "prefix".into())
}

fn declared(store: &Store, sequence: u64) -> usize {
    let cut = store.pin(Some(sequence)).unwrap();
    let p = store
        .feed(cut, sequence - 1, PageLimits::default())
        .unwrap();
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.items[0].sequence, sequence);
    assert!(p.next.is_none());
    p.decoded_bytes
}

struct Fixture {
    dir: tempfile::TempDir,
    report: backup::Report,
    overhead: [usize; 2],
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("seed");
        let package = dir.path().join("package");
        let mut writer = Store::create(&root, StoreOptions::default()).unwrap();
        writer.commit(&seed()).unwrap();
        drop(writer);
        let report = backup::backup(&root, &package, Default::default()).unwrap();
        assert_eq!(
            backup::verify(&package, Default::default()).unwrap(),
            report
        );

        // The store ID is part of canonical JSON. Use a separate copy of the
        // same prefix, not a constant overhead or the compressed frame length.
        let scratch = dir.path().join("calibration");
        assert_eq!(
            backup::restore(&package, &scratch, Default::default()).unwrap(),
            report
        );
        let mut store = Store::open(&scratch, StoreOptions::default()).unwrap();
        let overhead = [2, 3].map(|seq| {
            let n = 65_536;
            store.commit(&large(Shape::Sparse, seq, n)).unwrap();
            let extra = declared(&store, seq) - n;
            assert!((128..4096).contains(&extra));
            extra
        });
        Self {
            dir,
            report,
            overhead,
        }
    }

    fn restore(&self, root: &Path) -> Store {
        let package = self.dir.path().join("package");
        assert_eq!(
            backup::restore(&package, root, Default::default()).unwrap(),
            self.report
        );
        let writer = Store::open(root, StoreOptions { cache_bytes: CACHE }).unwrap();
        assert_eq!(writer.info().unwrap().store_id, self.report.store.store_id);
        assert!(writer.text_progress().unwrap().is_none());
        writer
    }
}

fn limited(store: &Store, covered: bool) -> &'static str {
    limited_at(store, 3, covered)
}

fn limited_at(store: &Store, at: u64, covered: bool) -> &'static str {
    let cut = store.pin(Some(at)).unwrap();
    let options = SearchOptions {
        selector: SearchSelector::All,
        examined: 8,
        ..Default::default()
    };
    match store.search(cut, TERM, &options) {
        Ok(page) => {
            assert!(covered);
            assert_eq!(page.path, SearchPath::Index);
            let scan = store
                .search(
                    cut,
                    TERM,
                    &SearchOptions {
                        selector: SearchSelector::All,
                        scan: true,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!((page.total_hits, page.items.len()), (2, 2));
            assert_eq!(page.items, scan.items);
            assert_eq!((page.documents, page.tokens), (scan.documents, scan.tokens));
            assert!(page.next.is_none());
            "index"
        }
        Err(Error::Limit("search exceeds examined budget")) if !covered => "limit",
        other => panic!("unexpected result of limited ranking: {:?}", other.err()),
    }
}

fn expected(arm: &Arm, sequence: u64) -> CommitRequest {
    match sequence {
        1 => seed(),
        2 | 3 => large(
            arm.shape,
            sequence,
            arm.payload_bytes[sequence as usize - 2],
        ),
        _ => traffic::request(arm.acks[(sequence - 4) as usize].slot),
    }
}

fn reconcile(store: &mut Store, arm: &Arm) {
    let cut = store.pin(None).unwrap();
    assert_eq!(cut.sequence, arm.final_head);
    let mut after = 0;
    let (mut events, mut bytes) = (0, 0);
    loop {
        let page = store.feed(cut, after, PageLimits::default()).unwrap();
        let audit = store.audit_page(cut, after, PageLimits::default()).unwrap();
        assert_eq!(page.cut, cut);
        assert_eq!(audit.next, page.next);
        assert_eq!(audit.transactions, page.items.len());
        assert!(!page.items.is_empty());
        events += audit.events as u64;
        bytes += audit.logical_payload_bytes;
        for row in page.items {
            after += 1;
            let request = expected(arm, after);
            assert_eq!((row.store_id, row.sequence), (cut.store_id, after));
            assert_eq!(row.request_id, request.request_id);
            assert_eq!(row.events.len(), request.mutations.len());
            for (ordinal, (version, m)) in row.events.iter().zip(&request.mutations).enumerate() {
                assert_eq!(
                    version.id,
                    crate::VersionId {
                        transaction: after,
                        ordinal: ordinal as u16
                    }
                );
                assert_eq!(version.entity, m.entity);
                assert_eq!(version.event_time, m.event_time);
                assert!(version.predecessor.is_none() && version.prior_live.is_none());
                assert!(
                    version.operation == m.operation,
                    "payload changed at {after}:{ordinal}"
                );
            }
            let replay = store.commit(&request).unwrap();
            assert_eq!(
                (replay.store_id, replay.sequence, replay.events),
                (cut.store_id, after, row.events.len() as u16)
            );
        }
        if page.next.is_none() {
            break;
        }
        assert_eq!(page.next, Some(after));
    }
    assert_eq!(
        (after, events, bytes),
        (arm.final_head, arm.final_events, arm.final_payload_bytes)
    );
    assert_eq!(store.pin(None).unwrap(), cut);
}

fn run(f: &Fixture, shape: Shape, delta: i8, refresh: bool, timed: bool) -> Arm {
    let dir = tempfile::tempdir_in(f.dir.path()).unwrap();
    let root = dir.path().join("arm");
    let mut store = f.restore(&root);
    let desired = [HALF, HALF.checked_add_signed(delta.into()).unwrap()];
    let payload_bytes = [HALF - f.overhead[0], desired[1] - f.overhead[1]];
    let first = large(shape, 2, payload_bytes[0]);
    let second = large(shape, 3, payload_bytes[1]);
    store.commit(&first).unwrap();
    // Enable coverage only after position 2 exists; otherwise that commit
    // would already maintain the complete index synchronously.
    let initial = store.index_text(Some(1)).unwrap();
    assert_eq!((initial.through, initial.head), (1, 2));
    let policy = MaintenanceOptions {
        mode: MaintenanceMode::Auto,
        rows: ROWS,
        interval_ms: 1,
    };
    let db = Database::new(store, false, 8, policy, None, None).unwrap();
    let limits = PageLimits {
        rows: ROWS,
        examined: ROWS,
        bytes: MAX_FRAME_BYTES,
    };
    let before = crate::search::analysis_count();
    let start = Instant::now();
    let original = TextBatch::prepare(&db.reader, limits).unwrap().unwrap();
    let prepare_ns = ns(start, Instant::now());
    assert_eq!(original.snapshot(), (1, 2));
    assert_eq!(crate::search::analysis_count() - before, 4);
    let intervening = Instant::now();
    let ack = db.writer().unwrap().commit(&second).unwrap();
    let intervening_ns = ns(intervening, Instant::now());
    assert_eq!(ack.sequence, 3);
    let decoded = [declared(&db.reader, 2), declared(&db.reader, 3)];
    assert_eq!(decoded, desired);
    let probe = Probe {
        refresh,
        events: Mutex::new(vec![]),
    };
    let install = |signal: &mut dyn FnMut(Instant)| {
        assert!(
            probe
                .publish_when_locked(&db, Batch::Text(original), |_| prepare_ns, signal)
                .unwrap()
        );
    };
    let (acks, signal_ns, ()) = if timed {
        traffic::measure(&db, install)
    } else {
        install(&mut |_| {});
        (Vec::new(), 0, ())
    };
    let mut observed = probe.events.into_inner().unwrap();
    assert_eq!(observed.len(), 1);
    let event = observed.pop().unwrap();
    let completed = refresh && delta <= 0;
    assert_eq!(event.refreshed, refresh);
    assert_eq!((event.original_rows, event.original_bytes), (1, HALF));
    assert_eq!(event.installed_rows, 1 + usize::from(completed));
    assert_eq!(
        crate::search::analysis_count() - before,
        4 + usize::from(refresh) * 4 * event.installed_rows
    );
    assert_eq!(
        event.installed_bytes,
        if completed {
            decoded.iter().sum::<usize>()
        } else {
            HALF
        }
    );
    assert!(signal_ns <= event.select_ns);
    if timed {
        assert!(
            acks.iter().any(|a| a.issue_ns < event.hold_ns),
            "no writer overlapped maintenance"
        );
    }
    let counters = db.maintenance.status(&db.writer().unwrap()).unwrap();
    assert_eq!(counters.store_id, f.report.store.store_id);
    assert_eq!(counters.options, policy);
    assert_eq!((counters.text_batches, counters.time_batches), (1, 0));
    assert_eq!(counters.text_transactions, event.installed_rows as u64);
    assert_eq!(counters.decoded_bytes, event.installed_bytes as u64);
    assert_eq!(counters.prepare_us, event.prepare_ns / 1000);
    assert!(counters.writer_us <= event.install_ns / 1000);
    assert_eq!(counters.text_pending, !completed);
    let progress = counters.text.unwrap();
    let n = acks.len() as u64;
    assert_eq!(progress.head, 3 + n);
    let postings = match shape {
        Shape::Sparse => 5,
        Shape::Dense256 => 1024,
        Shape::Overflow257 => 4,
    };
    assert_eq!(progress.complete, completed);
    assert_eq!(progress.through, if completed { 3 + n } else { 2 });
    assert_eq!(
        progress.postings,
        1 + event.installed_rows as u64 * postings + if completed { n } else { 0 }
    );
    let arm = Arm {
        shape,
        delta,
        refresh,
        payload_bytes,
        decoded,
        event,
        writer_us: counters.writer_us,
        signal_ns,
        intervening_ns,
        observed_through: progress.through,
        observed_postings: progress.postings,
        limited: limited(&db.reader, completed),
        final_head: 3 + n,
        final_events: 9 + n,
        final_payload_bytes: 6 + payload_bytes.iter().sum::<usize>() as u64 + n * 1024,
        acks,
    };
    if timed {
        println!(
            "QOREDB_COST_COUNTERS {}",
            serde_json::to_string(&counters).unwrap()
        );
        println!("QOREDB_COST_ARM {}", serde_json::to_string(&arm).unwrap());
    }
    finish(db, &root, &arm, progress, postings);
    arm
}

fn finish(db: Database, root: &Path, arm: &Arm, progress: TextProgress, postings: u64) {
    let (shape, payload_bytes) = (arm.shape, arm.payload_bytes);
    verify_rank(&db.reader, 2, shape, payload_bytes, true);
    verify_rank(&db.reader, 3, shape, payload_bytes, progress.through >= 3);
    if !arm.acks.is_empty() {
        verify_rank(
            &db.reader,
            arm.final_head,
            shape,
            payload_bytes,
            progress.complete,
        );
    }
    drop(db);
    let mut store = Store::open(root, StoreOptions::default()).unwrap();
    assert_eq!(store.text_progress().unwrap().unwrap(), progress);
    reconcile(&mut store, arm);
    let drained = store.index_text(None).unwrap();
    assert!(drained.complete);
    assert_eq!(
        (drained.through, drained.postings),
        (arm.final_head, 1 + 2 * postings + arm.acks.len() as u64)
    );
    assert_eq!(limited(&store, true), "index");
    verify_rank(&store, arm.final_head, shape, payload_bytes, true);
}

fn hex(hash: Sha256) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for b in hash.finalize().as_slice() {
        write!(result, "{b:02x}").unwrap();
    }
    result
}

fn fixture_pin() -> String {
    let mut file = File::open("/proc/self/exe").unwrap();
    let mut data = [0; 65536];
    let mut hash = Sha256::new();
    loop {
        let n = file.read(&mut data).unwrap();
        if n == 0 {
            return hex(hash);
        }
        hash.update(&data[..n]);
    }
}

#[test]
fn a_single_excess_decoded_byte_prevents_handoff() {
    let fixture = Fixture::new();
    let exact = run(&fixture, Shape::Sparse, 0, true, false);
    let over = run(&fixture, Shape::Sparse, 1, true, false);
    assert_eq!(exact.decoded[1] + 1, over.decoded[1]);
    assert_eq!(exact.observed_through, 3);
    assert_eq!(over.observed_through, 2);
    assert_eq!(over.event.installed_bytes, over.event.original_bytes);
}

#[test]
#[ignore = "explicit optimized byte-boundary experiment, not a unit-test timing gate"]
fn paired_cost() -> std::result::Result<(), &'static str> {
    if cfg!(debug_assertions) {
        return Err("use a release test harness");
    }
    let fixture = Fixture::new();
    let mut matrix = Vec::new();
    for shape in [Shape::Sparse, Shape::Dense256, Shape::Overflow257] {
        for delta in [-1, 0, 1] {
            for refresh in [false, true] {
                let arm = run(&fixture, shape, delta, refresh, false);
                println!(
                    "matrix {shape:?} {delta} {refresh}: through {}",
                    arm.observed_through
                );
                matrix.push(arm);
            }
        }
    }
    let mut timed = Vec::new();
    for (delta, first) in [(1, false), (0, true)] {
        for refresh in [first, !first] {
            let arm = run(&fixture, Shape::Dense256, delta, refresh, true);
            timed.push(arm);
        }
        if !first && !traffic::survived(&timed[0], &timed[1]) {
            break;
        }
    }
    let report = json!({"schema":"qoredb-goals/handoff-cost/v1","synthetic":true,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "store_id":fixture.report.store.store_id,
        "protocol_sha256":hex(Sha256::new().chain_update(PROTOCOL)),
        "fixture_sha256":fixture_pin(),"matrix":matrix,"timed":timed});
    println!("QOREDB_COST {report}");
    Ok(())
}
