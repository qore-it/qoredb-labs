//! Start arrivals when the racing commit returns, not when preparation ends.
use super::*;
use crate::search::analysis_count;

const PLAN: &[u8] = include_bytes!("../../../../../../../docs/research/handoff-reuse-protocol.md");
const SHAPE: Shape = Shape::Dense256;
const TERMS: u64 = 4 * 256;

#[derive(Serialize)]
struct Turn {
    reuse: bool,
    stage_start_ns: u64,
    stage_ns: u64,
    stage_head: u64,
    lock_ns: u64,
    rss_before: u64,
    rss_staged: u64,
    high_water: u64,
    staged_events: usize,
    staged_terms: usize,
    limited_head: &'static str,
    arm: Arm,
}

struct Observation {
    event: Event,
    intervening_ns: u64,
    stage_start_ns: u64,
    stage_ns: u64,
    stage_head: u64,
    lock_ns: u64,
    rss_staged: u64,
    staged_events: usize,
    staged_terms: usize,
}

fn memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let bytes = |name: &str| {
        status
            .lines()
            .find_map(|s| s.strip_prefix(name))
            .unwrap()
            .trim()
            .strip_suffix(" kB")
            .unwrap()
            .parse::<u64>()
            .unwrap()
            * 1024
    };
    (bytes("VmRSS:"), bytes("VmHWM:"))
}

fn prepare(db: &Database, reuse: bool) -> (TextBatch, u64) {
    let before = analysis_count();
    let start = Instant::now();
    let batch = if reuse {
        TextBatch::reuse_prefix(&db.reader).unwrap()
    } else {
        let limits = PageLimits {
            rows: ROWS,
            examined: ROWS,
            bytes: MAX_FRAME_BYTES,
        };
        TextBatch::prepare(&db.reader, limits).unwrap().unwrap()
    };
    let time = ns(start, Instant::now());
    assert_eq!(analysis_count() - before, 4);
    assert_eq!(batch.snapshot(), (1, 2));
    assert_eq!((batch.transactions(), batch.decoded_bytes), (1, HALF));
    (batch, time)
}

fn publish(
    db: &Database,
    prepared: (TextBatch, u64),
    second: &CommitRequest,
    reuse: bool,
    signal: &mut dyn FnMut(Instant),
) -> Observation {
    let (mut batch, prepare_ns) = prepared;
    let (previous, snapshot) = batch.snapshot();
    let original_rows = batch.transactions();
    let original_bytes = batch.decoded_bytes;
    let before = analysis_count();
    let start = Instant::now();
    let ack = db.writer().unwrap().commit(second).unwrap();
    let origin = Instant::now();
    signal(origin);
    let intervening_ns = ns(start, origin);
    assert_eq!((ack.sequence, ack.events), (3, 4));
    assert_eq!(analysis_count(), before);

    let staging = Instant::now();
    let stage_start_ns = ns(origin, staging);
    let (stage_head, stage_ns) = if reuse {
        let head = batch.extend_once(&db.reader).unwrap();
        (head, ns(staging, Instant::now()))
    } else {
        (snapshot, 0)
    };
    let installed_rows = batch.transactions();
    let installed_bytes = batch.decoded_bytes;
    let (staged_events, staged_terms) = batch.staged_size();
    assert_eq!(staged_events, 4 * installed_rows);
    assert_eq!(staged_terms, TERMS as usize * installed_rows);
    assert_eq!(analysis_count() - before, staged_events - 4);
    let rss_staged = memory().0;

    let analyses = analysis_count();
    let waiting = Instant::now();
    let mut writer = db.writer().unwrap();
    let locked = Instant::now();
    assert!(!db.stopping());
    let locked_head = writer.info().unwrap().head;
    assert!(locked_head >= stage_head);
    let installing = Instant::now();
    Batch::Text(batch)
        .install(&mut writer, &db.maintenance, (prepare_ns + stage_ns) / 1000)
        .unwrap();
    let installed = Instant::now();
    drop(writer);
    let released = Instant::now();
    assert_eq!(analysis_count(), analyses, "analysis on the exclusive path");
    let event = Event {
        previous,
        snapshot,
        locked_head,
        original_rows,
        original_bytes,
        refreshed: false,
        installed_rows,
        installed_bytes,
        prepare_ns,
        wait_ns: ns(waiting, locked),
        select_ns: ns(locked, installing),
        install_ns: ns(installing, installed),
        hold_ns: ns(locked, released),
    };
    Observation {
        event,
        intervening_ns,
        stage_start_ns,
        stage_ns,
        stage_head,
        lock_ns: ns(origin, locked),
        rss_staged,
        staged_events,
        staged_terms,
    }
}

fn trial(f: &Fixture, delta: i8, reuse: bool, timed: bool) -> Turn {
    let dir = tempfile::tempdir_in(f.dir.path()).unwrap();
    let root = dir.path().join("turn");
    let mut store = f.restore(&root);
    let desired = [HALF, HALF.checked_add_signed(delta.into()).unwrap()];
    let payload_bytes = [HALF - f.overhead[0], desired[1] - f.overhead[1]];
    store.commit(&large(SHAPE, 2, payload_bytes[0])).unwrap();
    let second = large(SHAPE, 3, payload_bytes[1]);
    assert_eq!(store.index_text(Some(1)).unwrap().through, 1);
    let policy = MaintenanceOptions {
        mode: MaintenanceMode::Auto,
        rows: ROWS,
        interval_ms: 1,
    };
    let db = Database::new(store, false, 8, policy, None, None).unwrap();
    let prepared = prepare(&db, reuse);
    let rss_before = memory().0;
    let install = |signal: &mut dyn FnMut(Instant)| publish(&db, prepared, &second, reuse, signal);
    let (acks, signal_ns, obs) = if timed {
        traffic::measure(&db, install)
    } else {
        (vec![], 0, install(&mut |_| {}))
    };
    let high_water = memory().1;
    let event = obs.event;
    let decoded = [declared(&db.reader, 2), declared(&db.reader, 3)];
    assert_eq!(decoded, desired);
    let fits = reuse && delta <= 0;
    assert_eq!(event.installed_rows, 1 + usize::from(fits));
    assert_eq!(
        event.installed_bytes,
        if fits { decoded[0] + decoded[1] } else { HALF }
    );
    assert!(signal_ns <= obs.stage_start_ns);
    let installed_through = event.previous + event.installed_rows as u64;
    let closed = event.locked_head == installed_through;
    let n = acks.len() as u64;
    let counters = db.maintenance.status(&db.writer().unwrap()).unwrap();
    assert_eq!(counters.store_id, f.report.store.store_id);
    assert_eq!(counters.options, policy);
    assert_eq!((counters.text_batches, counters.time_batches), (1, 0));
    assert_eq!(counters.text_transactions, event.installed_rows as u64);
    assert_eq!(counters.decoded_bytes, event.installed_bytes as u64);
    assert_eq!(
        counters.prepare_us,
        (event.prepare_ns + obs.stage_ns) / 1000
    );
    assert!(counters.writer_us <= event.install_ns / 1000);
    let progress = counters.text.unwrap();
    assert_eq!(progress.head, 3 + n);
    assert_eq!(progress.complete, closed);
    assert_eq!(
        progress.through,
        if closed { 3 + n } else { installed_through }
    );
    assert_eq!(
        progress.postings,
        1 + obs.staged_terms as u64 + if closed { n } else { 0 }
    );
    let arm = Arm {
        shape: SHAPE,
        delta,
        refresh: false,
        payload_bytes,
        decoded,
        event,
        writer_us: counters.writer_us,
        signal_ns,
        intervening_ns: obs.intervening_ns,
        acks,
        observed_through: progress.through,
        observed_postings: progress.postings,
        limited: limited(&db.reader, fits),
        final_head: 3 + n,
        final_events: 9 + n,
        final_payload_bytes: 6 + payload_bytes.iter().sum::<usize>() as u64 + n * 1024,
    };
    let turn = Turn {
        reuse,
        stage_start_ns: obs.stage_start_ns,
        stage_ns: obs.stage_ns,
        stage_head: obs.stage_head,
        lock_ns: obs.lock_ns,
        rss_before,
        rss_staged: obs.rss_staged,
        high_water,
        staged_events: obs.staged_events,
        staged_terms: obs.staged_terms,
        limited_head: limited_at(&db.reader, arm.final_head, closed),
        arm,
    };
    if timed {
        println!(
            "QOREDB_REUSE_COUNTERS {}",
            serde_json::to_string(&counters).unwrap()
        );
        println!(
            "QOREDB_REUSE_TURN {}",
            serde_json::to_string(&turn).unwrap()
        );
    }
    finish(db, &root, &turn.arm, progress, TERMS);
    turn
}

fn structural(f: &Fixture) {
    for delta in [-1, 0, 1] {
        let ordinary = run(f, SHAPE, delta, false, false);
        let refresh = run(f, SHAPE, delta, true, false);
        let staged = trial(f, delta, true, false);
        assert_eq!(ordinary.observed_through, 2);
        assert_eq!(staged.arm.observed_through, refresh.observed_through);
        assert_eq!(staged.arm.limited, refresh.limited);
        assert_eq!(
            staged.arm.event.installed_bytes,
            refresh.event.installed_bytes
        );
        println!(
            "QOREDB_REUSE_MATRIX {}",
            json!({"delta":delta,
            "ordinary":ordinary.observed_through,"refresh":refresh.observed_through,
            "reuse":staged.arm.observed_through,"ordinary_analyses":4,
            "refresh_analyses":4+4*refresh.event.installed_rows,
            "reuse_analyses":staged.staged_events,"exclusive_reuse_analyses":0})
        );
    }
}

fn within(control: &Turn, candidate: &Turn) -> bool {
    assert!(!control.reuse && candidate.reuse);
    traffic::writer_bounds(&control.arm, &candidate.arm)
        && [control, candidate]
            .iter()
            .all(|t| t.high_water <= 8 << 30 && t.arm.intervening_ns <= 100_000_000)
        && candidate.arm.intervening_ns <= control.arm.intervening_ns + 10_000_000
}

#[test]
#[ignore = "explicit post-ACK comparison on generated stores"]
fn paired_reuse() -> std::result::Result<(), &'static str> {
    if cfg!(debug_assertions) {
        return Err("use an optimized test harness");
    }
    let f = Fixture::new();
    structural(&f);
    let mut trials = vec![trial(&f, 1, false, true), trial(&f, 1, true, true)];
    if within(&trials[0], &trials[1]) {
        trials.push(trial(&f, 0, true, true));
        trials.push(trial(&f, 0, false, true));
    }
    let report = json!({"schema":"qoredb-goals/handoff-reuse/v1","synthetic":true,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "protocol_sha256":hex(Sha256::new().chain_update(PLAN)),
        "fixture_sha256":fixture_pin(),"store_id":f.report.store.store_id,"trials":trials});
    println!("QOREDB_REUSE {report}");
    Ok(())
}
