//! Matrix orchestration: four cells per repeat, counterbalanced launch order,
//! matched comparisons and one descriptive JSON report.

use std::collections::BTreeMap;
use std::io::Write;

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use super::options::{Options, ROOT_BUDGET_NOTE};
use super::runner::{CellRun, CellSpec};
use super::workspace::Workspace;
use super::{Result, STUDY_ID, cell_name, maintenance_name, mode_name, runner};

const CELLS: [(RecoveryMode, bool); 4] = [
    (RecoveryMode::Scan, false),
    (RecoveryMode::Scan, true),
    (RecoveryMode::AllocatorSnapshot, false),
    (RecoveryMode::AllocatorSnapshot, true),
];

pub fn run(options: &Options, out: &mut dyn Write) -> Result<bool> {
    let mut workspace = Workspace::create(&options.base, "matrix")?;
    let mut repeats = Vec::with_capacity(options.repeats as usize);
    let mut all_cells: Vec<CellRun> = Vec::new();
    for repeat in 0..options.repeats {
        let order = balanced_order(repeat);
        let launch_order: Vec<String> = order
            .iter()
            .map(|index| {
                let (mode, maintenance) = CELLS[*index];
                cell_name(mode, maintenance)
            })
            .collect();
        let mut cells = Vec::with_capacity(CELLS.len());
        let mut by_name = BTreeMap::new();
        for (launch_index, index) in order.into_iter().enumerate() {
            let (mode, maintenance) = CELLS[index];
            let spec = CellSpec {
                mode,
                maintenance,
                repeat,
                launch_index,
            };
            let cell = match runner::run(&mut workspace, options, spec) {
                Ok(cell) => cell,
                Err(error) => failed_cell(mode, maintenance, repeat, launch_index, error),
            };
            by_name.insert(cell_name(mode, maintenance), cell);
        }
        for name in &launch_order {
            let value = by_name.get(name).map(|cell| cell.value.clone());
            cells.push(json!({
                "name": name,
                "value": value,
            }));
        }
        let comparisons = compare_repeat(&by_name);
        repeats.push(json!({
            "repeat": repeat,
            "launch_order": launch_order,
            "cells": cells,
            "comparisons": comparisons,
        }));
        all_cells.extend(by_name.into_values());
    }

    let (cleanup, cleanup_ok) = if options.cleanup {
        let report = workspace.cleanup();
        let ok = report.refused.is_none();
        (
            json!({
                "requested": true,
                "removed_roots": report.removed_roots,
                "removed_files": report.removed_files,
                "workspace_removed": report.workspace_removed,
                "preserved": report.preserved,
                "refused": report.refused,
            }),
            ok,
        )
    } else {
        (
            json!({
                "requested": false,
                "reason": "evidence files retained; measured cell roots were removed as each cell completed. Pass --cleanup to remove only identities created by this invocation.",
            }),
            true,
        )
    };
    let summary = summary::summarize(&all_cells, options);
    let controls = controls(&all_cells, options, cleanup_ok);
    let ok = controls
        .iter()
        .all(|check| check["ok"] == Value::Bool(true));
    let report = json!({
        "study": STUDY_ID,
        "claim": "none",
        "baseline": "synthetic bounded profile; not a multi-PB capacity, throughput SLO, device-cause or cgroup claim",
        "not_an_slo": true,
        "synthetic_profile": {
            "initial_history_bytes": options.initial_mib * 1024 * 1024,
            "initial_batches": options.initial_batches,
            "entities": options.entities,
            "write_bytes": options.write_bytes,
            "paced_cycles": options.paced_cycles,
            "burst_cycles": options.burst_cycles,
            "paced_interval_us": options.paced_interval_us,
            "burst_interval_us": options.burst_interval_us,
            "seed": options.seed,
            "planned_ops_per_cell": options.planned_ops(),
            "note": "the same fixed-size initial history and deterministic input/arrival plan are used for all four cells in a repeat",
            "future_profiles": "larger synthetic profiles or an authorized export profile can use the same plan; this study reads no owner data",
        },
        "method": {
            "owner": "one process owns one writable Store; all writes, pinned reads and maintenance pages are serialized through that owner",
            "queue": "a deterministic virtual FCFS arrival plan offers operations. offered_at is model time; queued = model_now - offered_at; completion = queue + actual service. The model clock advances only by measured owner service durations, so the owner never sleeps and this is not a wall-clock arrival generator.",
            "paced_segment": "operations are offered at the paced interval; the single owner is expected to keep up. The paced queue is bounded only by the bounded plan so a slow operation is measured as queue latency instead of silently dropping a declared goal; peak paced backlog is reported.",
            "burst_segment": "operations are offered at the burst interval into the same queue and the --max-backlog cap is enforced; overflow refusals are measured here and do not change the paced goals",
            "measurement_window": "starts at the first offered operation and ends when the bounded plan is refused, abandoned at a declared cap, or serviced. Seed and post-window oracle verification are timed separately and never folded into load latency.",
            "harness_accounting": "expected-workload generation is timed as window.harness_ns. Evidence encoding and the random-access harness calls happen in the same process and their wall time is inside window.wall_ns, but they are not counted as product service time.",
            "backlog": "the paced queue is bounded by the offered plan and reports its peak; the burst segment enforces --max-backlog. A burst offer above the cap is counted as offered but refused, never attempted or retried. Plan entries beyond a wall or volume cap are reported as not offered or abandoned.",
            "maintenance": "one bounded audit_page per cycle runs in the same owner between offered operations. Audit pages validate index/authority consistency; this is not a device scrub, runs no compaction and makes no parallel-lane claim.",
            "durability": "Store::commit keeps immediate durability and two-phase commit. Pinned reads and feed catch-up use durable cuts only. No failure is injected; this compares the configured modes on one clean lifecycle.",
            "mode_counterbalance": "the four cell launch orders rotate with the repeat number; four repeats place each cell once in each position. Each cell name is stable and the launch order is recorded",
            "ranking": "descriptive only. Throughput is completed client operations per owner service second, with maintenance service in the denominator. A pair is ranked only when both cells pass correctness, accounting, goals and bounds. Correctness drift withholds a rank.",
        },
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cache_control": "uncontrolled",
            "note": "OS page cache, filesystem allocation and prior runs are not flushed or isolated. Timings are descriptive observations, not cold-cache or device-level results.",
        },
        "limits": {
            "per_cell_wall_ms": options.max_wall_ms,
            "per_cell_wall_scope": "seeding and the measured load window are each bounded by the cell wall limit; the post-window oracle is timed separately",
            "max_backlog_ops": options.max_backlog,
            "max_write_bytes": options.max_write_bytes,
            "max_evidence_bytes": options.max_evidence_bytes,
            "estimated_peak_bytes": options.estimated_peak_bytes(),
            "disk": ROOT_BUDGET_NOTE,
            "cleanup_scope": "only roots, evidence files and the workspace captured by this invocation",
        },
        "not_measured": [
            "device-level I/O bytes and cgroup io counters",
            "cold cache, power loss, crash recovery selection (see the recovery study)",
            "network clients, concurrent readers or parallel maintainers",
            "compaction or any background rewrite",
            "multi-PB capacity or a production SLO",
        ],
        "options": {
            "repeats": options.repeats,
            "cleanup": options.cleanup,
            "evidence": options.evidence,
            "base": options.base.display().to_string(),
        },
        "repeats": repeats,
        "summary": summary,
        "controls": controls,
        "ok": ok,
        "cleanup": cleanup,
    });
    if options.pretty {
        let text = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out, "{text}").map_err(|error| error.to_string())?;
    } else {
        serde_json::to_writer(&mut *out, &report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out).map_err(|error| error.to_string())?;
    }
    out.flush().map_err(|error| error.to_string())?;
    Ok(ok)
}

fn balanced_order(repeat: u32) -> Vec<usize> {
    let shift = (repeat as usize) % CELLS.len();
    (0..CELLS.len())
        .map(|index| (index + shift) % CELLS.len())
        .collect()
}

fn failed_cell(
    mode: RecoveryMode,
    maintenance: bool,
    repeat: u32,
    launch_index: usize,
    error: String,
) -> CellRun {
    CellRun {
        value: json!({
            "name": cell_name(mode, maintenance),
            "mode": mode_name(mode),
            "maintenance": maintenance_name(maintenance),
            "repeat": repeat,
            "launch_index": launch_index,
            "eligible": false,
            "correctness_ok": false,
            "error": error,
        }),
        eligible: false,
        correctness_ok: false,
        goals_met: false,
        bounded: false,
        throughput: None,
        p99_completion_ns: None,
        refusals: 0,
    }
}

fn compare_repeat(cells: &BTreeMap<String, CellRun>) -> Vec<Value> {
    let pairs = [
        (
            "scan_vs_allocator_snapshot_maintenance_off",
            cell_name(RecoveryMode::Scan, false),
            cell_name(RecoveryMode::AllocatorSnapshot, false),
        ),
        (
            "scan_vs_allocator_snapshot_maintenance_on",
            cell_name(RecoveryMode::Scan, true),
            cell_name(RecoveryMode::AllocatorSnapshot, true),
        ),
        (
            "maintenance_off_vs_on_scan",
            cell_name(RecoveryMode::Scan, false),
            cell_name(RecoveryMode::Scan, true),
        ),
        (
            "maintenance_off_vs_on_allocator_snapshot",
            cell_name(RecoveryMode::AllocatorSnapshot, false),
            cell_name(RecoveryMode::AllocatorSnapshot, true),
        ),
    ];
    pairs
        .iter()
        .map(|(name, left, right)| comparison(name, cells.get(left), cells.get(right)))
        .collect()
}

fn comparison(name: &str, left: Option<&CellRun>, right: Option<&CellRun>) -> Value {
    let (Some(left), Some(right)) = (left, right) else {
        return json!({
            "name": name,
            "eligible": false,
            "rank": Value::Null,
            "withheld_reason": "a cell did not produce a report",
        });
    };
    if !left.eligible || !right.eligible {
        return json!({
            "name": name,
            "eligible": false,
            "rank": Value::Null,
            "withheld_reason": withheld_reason(left, right),
            "left_eligible": left.eligible,
            "right_eligible": right.eligible,
        });
    }
    let delta = match (left.throughput, right.throughput) {
        (Some(a), Some(b)) => Some(a - b),
        _ => None,
    };
    json!({
        "name": name,
        "eligible": true,
        "basis": "completed client operations per owner service second (maintenance service is in the denominator); higher is descriptive only",
        "left_throughput_ops_per_service_second": left.throughput,
        "right_throughput_ops_per_service_second": right.throughput,
        "delta": delta,
        "faster": match (left.throughput, right.throughput) {
            (Some(a), Some(b)) if a > b => Some("left"),
            (Some(a), Some(b)) if b > a => Some("right"),
            (Some(_), Some(_)) => Some("tie"),
            _ => None,
        },
        "left_p99_paced_completion_ns": left.p99_completion_ns,
        "right_p99_paced_completion_ns": right.p99_completion_ns,
        "left_refused_overflow": left.refusals,
        "right_refused_overflow": right.refusals,
    })
}

fn withheld_reason(left: &CellRun, right: &CellRun) -> String {
    let describe = |cell: &CellRun| -> String {
        if !cell.correctness_ok {
            "correctness".into()
        } else if !cell.goals_met {
            "goals".into()
        } else if !cell.bounded {
            "bounded".into()
        } else if cell.value.get("error").is_some() {
            "error".into()
        } else {
            "ineligible".into()
        }
    };
    format!(
        "ranking withheld: left {}, right {}; failures are captured, not ranked on correctness drift",
        describe(left),
        describe(right)
    )
}

fn controls(cells: &[CellRun], options: &Options, cleanup_ok: bool) -> Vec<Value> {
    let all_completed = cells.iter().all(|cell| cell.value.get("error").is_none());
    let oracles = cells
        .iter()
        .all(|cell| cell.value["oracle"]["ok"] == Value::Bool(true));
    let accounting = cells
        .iter()
        .all(|cell| cell.value["accounting_ok"] == Value::Bool(true));
    let goals = cells.iter().all(|cell| cell.goals_met);
    let bounded = cells.iter().all(|cell| cell.bounded);
    let mismatches: u64 = cells
        .iter()
        .map(|cell| {
            let audit = &cell.value["read_verification"];
            audit["latest_mismatch"].as_u64().unwrap_or(0)
                + audit["temporal_mismatch"].as_u64().unwrap_or(0)
                + audit["range_mismatch"].as_u64().unwrap_or(0)
                + audit["feed_mismatch"].as_u64().unwrap_or(0)
                + audit["identity_mismatch"].as_u64().unwrap_or(0)
        })
        .sum();
    let maintenance = cells.iter().all(|cell| {
        cell.value["maintenance"] != Value::String("maintenance_on".into())
            || cell.value["maintenance_progress"]["ticks"]
                .as_u64()
                .is_some_and(|ticks| ticks > 0)
    });
    let feed = cells.iter().all(|cell| {
        cell.value["read_verification"]["feed_checked_rows"]
            .as_u64()
            .is_some_and(|rows| rows > 0)
    });
    let evidence = cells.iter().all(|cell| {
        !options.evidence
            || cell.value["evidence"]["lines"]
                .as_u64()
                .is_some_and(|lines| lines > 0)
            || cell.value.get("error").is_some()
    });
    let roots_removed = cells.iter().all(|cell| {
        cell.value.get("error").is_some() || cell.value["root_removed"] == Value::Bool(true)
    });
    vec![
        check(
            "all_cells_completed",
            all_completed,
            "a cell failed before producing a report",
        ),
        check(
            "all_oracles_pass",
            oracles,
            "a whole-identity or feed oracle failed",
        ),
        check(
            "all_accounting_identities_hold",
            accounting,
            "offered/attempted/committed accounting did not reconcile",
        ),
        check(
            "paced_goals_met",
            goals,
            "a cell did not complete its declared paced goals",
        ),
        check(
            "all_cells_bounded",
            bounded,
            "a cell hit its declared wall cap",
        ),
        check(
            "zero_read_or_identity_mismatches",
            mismatches == 0,
            "a point/range/feed identity expectation drifted",
        ),
        check(
            "maintenance_progress_recorded",
            maintenance,
            "a maintenance-on cell made no audit progress",
        ),
        check(
            "feed_catchup_verified",
            feed,
            "no durable feed rows were verified",
        ),
        check(
            "evidence_written",
            evidence,
            "per-operation evidence was not written",
        ),
        check(
            "cell_roots_removed_or_reported",
            roots_removed,
            "a measured cell root was not removed",
        ),
        check(
            "cleanup_identity_scope",
            cleanup_ok,
            "cleanup did not reach the identity-scoped empty state",
        ),
    ]
}

fn check(name: &str, ok: bool, detail: &str) -> Value {
    json!({
        "name": name,
        "ok": ok,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    })
}

mod summary;

#[cfg(test)]
mod tests;
