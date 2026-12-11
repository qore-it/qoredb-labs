use std::env;
use std::time::Instant;

use serde::Serialize;

use super::super::CheckpointStore;
use super::state;
use super::support;
use crate::Selector;
use crate::two_unit::Unit;

const FULL: &str = "QOREDB_CHECKPOINT_STUDY_FULL";

#[derive(Serialize)]
struct Cell {
    cold_transactions: u64,
    tail_decisions: u64,
    checkpoint_generation: u64,
    newest_generation: u64,
    checkpoint_file_bytes: u64,
    replayed_records: u64,
    replayed_bytes: u64,
    replay_base_read_bytes: u64,
    checkpoint_read_bytes_at_open: u64,
    checkpoint_read_bytes: u64,
    ready_ns: u128,
}

#[test]
fn checkpoint_work() {
    let full = env::var(FULL).as_deref() == Ok("1");
    let sizes: &[u64] = if full { &[16, 256, 1024] } else { &[16] };
    let mut cells = Vec::new();
    for &count in sizes {
        cells.push(measure(count));
    }
    screen(&cells, full);
}

/// Recovers from the older generation, then verifies the fixed logical tail.
fn measure(count: u64) -> Cell {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, count);
    let head = prepared.head;
    assert_eq!(head, count + support::TAIL_COMMITS);
    let expected = state::capture(&prepared.store, &root);
    assert_eq!(expected.info.head, head);
    assert_eq!(expected.info.logical_payload_bytes, 10);
    assert_eq!(prepared.store.recovery_work().replayed_records, 0);
    drop(prepared.store);

    let newest = support::checkpoint_path(&root, 1);
    assert!(newest.is_file(), "the newest checkpoint must exist");
    std::fs::remove_file(&newest).expect("remove the newest checkpoint");

    let started = Instant::now();
    let mut store = CheckpointStore::open(&root, support::options())
        .expect("recover from the older generation");
    let cut = store.pin(None).expect("pin recovered head");
    let first = store
        .point(cut, "tail-alpha", Selector::Latest)
        .expect("first pinned lookup")
        .expect("tail-alpha is visible");
    let ready_ns = started.elapsed().as_nanos();
    let work = store.recovery_work();

    // Correctness asserts. The work screen is assessed separately below.
    assert_eq!(support::payload(&first), "alpha");
    assert_eq!(first.id.transaction, count + 1);
    assert_eq!(work.checkpoint_generation, 0);
    assert_eq!(work.replayed_records, support::TAIL_DECISIONS);
    assert!(work.replayed_bytes > 0, "replay must read journal bytes");
    assert!(
        work.checkpoint_read_bytes > 0,
        "recovery must read the stored checkpoint header"
    );
    assert_eq!(
        work.checkpoint_file_bytes,
        support::checkpoint_len(&root, 0)
    );
    let recovered = state::capture(&store, &root);
    assert_eq!(
        recovered, expected,
        "head, pinned reads, feed, audit and pack placement must match the pre-loss reference"
    );
    assert!(
        !store.seal(2, 9, Unit::Odd).expect("seal after replay"),
        "the sealed cold range must survive replay"
    );
    assert!(
        !store.relocate(3, Unit::Odd).expect("relocate after replay"),
        "the packed-unit move must survive replay"
    );

    let reference = support::reference(&tmp.path().join("reference"), count);
    state::assert_against_reference(&store, &reference, head);

    let cell = Cell {
        cold_transactions: count,
        tail_decisions: support::TAIL_DECISIONS,
        checkpoint_generation: work.checkpoint_generation,
        newest_generation: work.newest_generation,
        checkpoint_file_bytes: work.checkpoint_file_bytes,
        replayed_records: work.replayed_records,
        replayed_bytes: work.replayed_bytes,
        replay_base_read_bytes: work.replay_base_read_bytes,
        checkpoint_read_bytes_at_open: work.checkpoint_read_bytes_at_open,
        checkpoint_read_bytes: work.checkpoint_read_bytes,
        ready_ns,
    };
    println!(
        "checkpoint-work {}",
        serde_json::to_string(&cell).expect("cell json")
    );
    cell
}

/// Refutable work screen. Correctness is asserted in `measure`; this verdict is
/// emitted after all cells so the evidence can refute the 256 KiB / 2x claim.
fn screen(cells: &[Cell], full: bool) {
    let smallest = cells
        .first()
        .expect("at least one measurement")
        .checkpoint_read_bytes;
    let largest = cells
        .last()
        .expect("at least one measurement")
        .checkpoint_read_bytes;
    let max = cells
        .iter()
        .map(|cell| cell.checkpoint_read_bytes)
        .max()
        .expect("at least one measurement");
    let within_budget = max <= support::CHECKPOINT_BUDGET_BYTES;
    let within_growth = !full || largest <= 2 * smallest;
    println!(
        "checkpoint-screen {}",
        serde_json::json!({
            "smallest_read_bytes": smallest,
            "largest_read_bytes": largest,
            "max_read_bytes": max,
            "budget_bytes": support::CHECKPOINT_BUDGET_BYTES,
            "within_budget": within_budget,
            "within_growth": within_growth,
            "full": full,
        })
    );
}
