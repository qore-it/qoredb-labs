//! Measured indexed rotations: changed-page bound, file bytes and fallback.

use std::env;
use std::fs;
use std::time::Instant;

use serde::Serialize;
use serde_json::json;

use super::super::FusedStore;
use super::support;
use crate::two_unit::checkpoint::write_study::{OPTIONS, request, seed};

const FULL_ENV: &str = "QOREDB_INDEXED_CHECKPOINT_FULL";
const SMOKE_SIZES: &[u64] = &[16];
const FULL_SIZES: &[u64] = &[16, 256, 1024];
const TAIL_DECISIONS: u64 = 4;
const PAGE: u64 = support::PAGE;
const ENVELOPE_MS: f64 = 21.4;

#[derive(Serialize)]
struct Rotation {
    index: u64,
    head: u64,
    generation: u64,
    logical_image_bytes: u64,
    changed_pages: u64,
    map_reads: u64,
    map_blocks_written: u64,
    data_blocks_written: u64,
    construction_read_bytes: u64,
    prepare_checkpoint_read_bytes: u64,
    prepare_lane_read_bytes: u64,
    reopen_checkpoint_read_bytes: u64,
    reopen_lane_read_bytes: u64,
    written_bytes: u64,
    file_bytes: u64,
    elapsed_ns: u64,
    wall_ns: u64,
    pinned_exact: bool,
}

#[derive(Serialize)]
struct Reopen {
    selected_generation: u64,
    newest_generation: u64,
    replayed_records: u64,
    replayed_bytes: u64,
    checkpoint_read_bytes_at_open: u64,
    replay_base_read_bytes: u64,
    verified_lane_bytes: u64,
    elapsed_ns: u64,
    prefix_exact: bool,
    pinned_exact: bool,
    retry_exact: bool,
}

#[derive(Serialize)]
struct Cell {
    cold_transactions: u64,
    bootstrap_elapsed_ns: u64,
    tail_decisions: u64,
    final_head: u64,
    rotations: Vec<Rotation>,
    reopen: Reopen,
}

pub(super) fn run() {
    let full_requested = env::var(FULL_ENV).as_deref() == Ok("1");
    let release = !cfg!(debug_assertions);
    let full = full_requested && release;
    let sizes: &[u64] = if full { FULL_SIZES } else { SMOKE_SIZES };
    let mut cells = Vec::new();
    for &count in sizes {
        let cell = measure(count);
        println!(
            "indexed-checkpoint-cell {}",
            serde_json::to_string(&cell).expect("cell json")
        );
        cells.push(cell);
    }
    let decision = screen(&cells, full, full_requested, release);
    println!(
        "indexed-checkpoint-decision {}",
        serde_json::to_string(&decision).expect("decision json")
    );
}

/// Reuses the fused study's seed and first eight offers without pacing.
fn measure(count: u64) -> Cell {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let started = Instant::now();
    let mut store =
        FusedStore::create_indexed_with_initial(&root, OPTIONS, |units| Ok(seed(units, count)))
            .expect("create indexed checkpoint from the closed cold seed");
    store.checkpoint().expect("prepare the empty tail anchors");
    let bootstrap_elapsed_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let cold_head = count;
    assert_eq!(store.info().expect("cold info").head, cold_head);

    let entities = pinned_entities(count);
    let pinned = support::capture_points(&store, cold_head, &entities);

    let mut rotations = Vec::new();
    let mut retries = Vec::new();
    for index in 0..2u64 {
        let base = index * TAIL_DECISIONS;
        for pair_index in 0..2u64 {
            let first = request(base + 2 * pair_index);
            let second = request(base + 2 * pair_index + 1);
            let receipts = store.commit_pair(&first, &second).expect("tail pair");
            retries.push((first, second, receipts));
        }
        let head = store.info().expect("tail info").head;
        assert_eq!(head, cold_head + (index + 1) * TAIL_DECISIONS);
        let before = support::capture_points(&store, head, &entities);
        let started = Instant::now();
        store.checkpoint().expect("measured indexed rotation");
        let wall_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let work = store
            .checkpoint_work()
            .expect("a measured rotation reports indexed work");
        let after = support::capture_points(&store, head, &entities);
        let pinned_exact = after == before;
        assert!(pinned_exact, "rotation {index} changed a pinned cut");
        assert!(work.changed_pages > 0, "rotation {index} changes pages");
        assert!(
            work.construction_read_bytes > 0,
            "rotation {index} must charge the old header and boundary reads to construction"
        );
        assert!(
            work.prepare_checkpoint_read_bytes > 0,
            "rotation {index} must charge the prepare reads"
        );
        assert!(
            work.reopen_checkpoint_read_bytes > 0,
            "rotation {index} must charge the reopen reads"
        );
        assert!(
            work.elapsed_ns > 0,
            "rotation {index} must charge elapsed time"
        );
        let generation = store.recovery_work().newest_generation;
        let file_bytes = fs::metadata(support::checkpoint_path(&root, generation))
            .expect("stat the newly published generation")
            .len();
        assert_eq!(
            file_bytes, work.written_bytes,
            "rotation {index}: instrumented bytes must equal the generation file bytes"
        );
        rotations.push(Rotation {
            index,
            head,
            generation,
            logical_image_bytes: work.logical_image_bytes,
            changed_pages: work.changed_pages,
            map_reads: work.map_reads,
            map_blocks_written: work.map_blocks_written,
            data_blocks_written: work.data_blocks_written,
            construction_read_bytes: work.construction_read_bytes,
            prepare_checkpoint_read_bytes: work.prepare_checkpoint_read_bytes,
            prepare_lane_read_bytes: work.prepare_lane_read_bytes,
            reopen_checkpoint_read_bytes: work.reopen_checkpoint_read_bytes,
            reopen_lane_read_bytes: work.reopen_lane_read_bytes,
            written_bytes: work.written_bytes,
            file_bytes,
            elapsed_ns: work.elapsed_ns,
            wall_ns,
            pinned_exact,
        });
    }
    assert_eq!(
        support::capture_points(&store, cold_head, &entities),
        pinned,
        "the cold pin must survive both rotations"
    );

    let final_head = store.info().expect("final info").head;
    assert_eq!(final_head, cold_head + 2 * TAIL_DECISIONS);
    let expected = support::capture(&store);
    let newest = store.recovery_work().newest_generation;
    drop(store);

    let newest_path = support::checkpoint_path(&root, newest);
    assert!(
        newest_path.is_file(),
        "the newest generation pack must exist before its removal"
    );
    support::remove_checkpoint(&root, newest).expect("remove the newest generation pack");
    let started = Instant::now();
    let mut store = FusedStore::open(&root, OPTIONS).expect("fall back to the older generation");
    let open_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    assert_eq!(
        store.info().expect("reopened info").head,
        final_head,
        "the acknowledged head must survive newest-pack loss"
    );
    let recovery = store.recovery_work();
    assert!(
        recovery.checkpoint_generation < newest,
        "removing the newest pack must select an older generation"
    );
    assert_eq!(
        recovery.checkpoint_generation,
        newest - 1,
        "the older anchor is the previous generation"
    );
    assert_eq!(
        recovery.replayed_records, TAIL_DECISIONS,
        "the older anchor replays exactly the last rotation"
    );
    assert_eq!(
        support::capture(&store),
        expected,
        "the older generation plus redo must reproduce the acknowledged prefix"
    );
    let pinned_exact = support::capture_points(&store, cold_head, &entities) == pinned;
    assert!(
        pinned_exact,
        "the cold pin must stay exact after the fallback"
    );
    let mut retry_exact = true;
    for (first, second, receipts) in &retries {
        retry_exact &= store
            .commit_pair(first, second)
            .expect("exact retry after fallback")
            == *receipts;
    }
    assert!(
        retry_exact,
        "every acknowledged tail decision must replay as an exact retry"
    );

    Cell {
        cold_transactions: count,
        bootstrap_elapsed_ns,
        tail_decisions: 2 * TAIL_DECISIONS,
        final_head,
        rotations,
        reopen: Reopen {
            selected_generation: recovery.checkpoint_generation,
            newest_generation: recovery.newest_generation,
            replayed_records: recovery.replayed_records,
            replayed_bytes: recovery.replayed_bytes,
            checkpoint_read_bytes_at_open: recovery.checkpoint_read_bytes_at_open,
            replay_base_read_bytes: recovery.replay_base_read_bytes,
            verified_lane_bytes: recovery.verified_lane_bytes,
            elapsed_ns: open_ns,
            prefix_exact: true,
            pinned_exact,
            retry_exact,
        },
    }
}

fn pinned_entities(count: u64) -> Vec<String> {
    let mut entities = Vec::new();
    for index in [0, count / 2, count.saturating_sub(1)] {
        entities.push(format!("cold-{index:06}"));
    }
    entities.extend(["alpha-00", "beta-00", "alpha-07", "beta-07", "absent-key"].map(String::from));
    entities
}

/// Refutable work screen. Correctness is asserted in `measure`; this verdict
/// covers the derived D bound, the growth comparison and the reported latency.
fn screen(cells: &[Cell], full: bool, full_requested: bool, release: bool) -> serde_json::Value {
    let mut rows = Vec::new();
    let mut d_ok = true;
    for cell in cells {
        for rotation in &cell.rotations {
            let d = rotation.changed_pages;
            let map_cap = 3 * (d + 1);
            let data_ok = rotation.data_blocks_written <= d;
            let map_ok = rotation.map_blocks_written <= map_cap;
            let reads_ok = rotation.map_reads <= map_cap;
            let bytes_ok = rotation.written_bytes == rotation.file_bytes
                && rotation.written_bytes
                    == PAGE * (1 + rotation.data_blocks_written + rotation.map_blocks_written);
            let construction_ok = rotation.construction_read_bytes <= PAGE * (map_cap + 5);
            d_ok &= data_ok && map_ok && reads_ok && bytes_ok && construction_ok;
            rows.push(json!({
                "cold_transactions": cell.cold_transactions,
                "rotation": rotation.index,
                "d": d,
                "data_cap": d,
                "map_cap": map_cap,
                "data_blocks_written": rotation.data_blocks_written,
                "map_blocks_written": rotation.map_blocks_written,
                "map_reads": rotation.map_reads,
                "written_bytes": rotation.written_bytes,
                "file_bytes": rotation.file_bytes,
                "data_ok": data_ok,
                "map_ok": map_ok,
                "reads_ok": reads_ok,
                "bytes_ok": bytes_ok,
                "construction_ok": construction_ok,
            }));
        }
    }

    let growth_checked = full && cells.len() >= 2;
    let (logical_ok, writes_ok, growth) = if growth_checked {
        let small = &cells[0];
        let large = &cells[cells.len() - 1];
        let logical_small = small.rotations[0].logical_image_bytes;
        let logical_large = large.rotations[0].logical_image_bytes;
        let logical_ok = small.rotations.iter().zip(&large.rotations).all(|(a, b)| {
            a.logical_image_bytes > 0 && b.logical_image_bytes >= 4 * a.logical_image_bytes
        });
        let mut writes_ok = true;
        let mut per_rotation = Vec::new();
        for index in 0..small.rotations.len().min(large.rotations.len()) {
            let small_bytes = small.rotations[index].written_bytes;
            let large_bytes = large.rotations[index].written_bytes;
            let within = small_bytes > 0 && large_bytes <= 2 * small_bytes;
            writes_ok &= within;
            per_rotation.push(json!({
                "rotation": index,
                "small_bytes": small_bytes,
                "large_bytes": large_bytes,
                "ratio": if small_bytes > 0 { large_bytes as f64 / small_bytes as f64 } else { f64::INFINITY },
                "within_2x": within,
            }));
        }
        (
            logical_ok,
            writes_ok,
            json!({
                "checked": true,
                "small_cold_transactions": small.cold_transactions,
                "large_cold_transactions": large.cold_transactions,
                "logical_small": logical_small,
                "logical_large": logical_large,
                "logical_ratio": if logical_small > 0 { logical_large as f64 / logical_small as f64 } else { f64::INFINITY },
                "logical_min_4x": logical_ok,
                "rotations": per_rotation,
                "written_within_2x": writes_ok,
            }),
        )
    } else {
        (
            true,
            true,
            json!({
                "checked": false,
                "reason": if full { "single size" } else if full_requested { "full cells require a release build" } else { "set QOREDB_INDEXED_CHECKPOINT_FULL=1 in a release build" },
            }),
        )
    };

    let max_ms = cells
        .iter()
        .flat_map(|cell| cell.rotations.iter())
        .map(|rotation| rotation.elapsed_ns as f64 / 1_000_000.0)
        .fold(0.0f64, f64::max);
    let within_envelope = max_ms <= ENVELOPE_MS;

    json!({
        "control": "indexed_checkpoint_work",
        "full_requested": full_requested,
        "release": release,
        "full_ran": full,
        "decision_eligible": growth_checked,
        "qualification_evidence": false,
        "sizes": cells.iter().map(|cell| cell.cold_transactions).collect::<Vec<_>>(),
        "d_bound": {
            "pass": d_ok,
            "rule": "data blocks <= D, map blocks <= 3*(D+1), map reads <= 3*(D+1), one header",
            "rows": rows,
        },
        "growth": growth,
        "latency": {
            "envelope_ms": ENVELOPE_MS,
            "max_rotation_ms": max_ms,
            "within_envelope": within_envelope,
            "gate": "reported separately from the work screen",
        },
        "work_screen": if d_ok && logical_ok && writes_ok { "pass" } else { "refute" },
    })
}
