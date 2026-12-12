//! Matrix orchestration: four matched cells per repeat, counterbalanced launch
//! order, descriptive comparisons and the `qoredb-audit-study/v1` report.

use std::collections::BTreeMap;
use std::io::Write;

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use super::options::{Options, ROOT_BUDGET_NOTE};
use super::runner::{self, CellOutcome, CellSpec};
use super::workspace::Workspace;
use super::{CLAIM, LaneKind, OPS_PER_CYCLE, Result, SCHEMA, cell_name, lane_name, mode_name};

const CELLS: [(RecoveryMode, LaneKind); 4] = [
    (RecoveryMode::Scan, LaneKind::Inline),
    (RecoveryMode::Scan, LaneKind::Separate),
    (RecoveryMode::AllocatorSnapshot, LaneKind::Inline),
    (RecoveryMode::AllocatorSnapshot, LaneKind::Separate),
];

pub fn run(options: &Options, out: &mut dyn Write) -> Result<bool> {
    if options.sync_load_diagnostic {
        return super::sync_load::run(options, out);
    }
    if options.write_diagnostic {
        return super::diag::run(options, out);
    }
    run_audit(options, out)
}

fn run_audit(options: &Options, out: &mut dyn Write) -> Result<bool> {
    let mut workspace = Workspace::create(&options.base, "matrix")?;
    let fixture = options.fixture()?;
    let input_digest = fixture.input_digest()?;
    let mut cells = Vec::with_capacity(options.repeats as usize * CELLS.len());
    let mut repeats = Vec::with_capacity(options.repeats as usize);
    let mut comparisons = Vec::new();
    for repeat in 0..options.repeats {
        let order = balanced_order(repeat);
        let mut launch_order = Vec::new();
        let mut by_name: BTreeMap<String, CellOutcome> = BTreeMap::new();
        for (launch_index, index) in order.into_iter().enumerate() {
            let (mode, lane) = CELLS[index];
            let name = cell_name(mode, lane);
            let spec = CellSpec {
                mode,
                lane,
                repeat,
                launch_index,
                label: name.clone(),
                load: None,
            };
            let outcome = runner::run(&mut workspace, options, &fixture, &input_digest, &spec);
            launch_order.push(name.clone());
            by_name.insert(name, outcome);
        }
        for name in &launch_order {
            if let Some(outcome) = by_name.get(name) {
                cells.push(outcome.value.clone());
            }
        }
        let pairs = compare_repeat(repeat, &by_name);
        comparisons.extend(pairs.iter().cloned());
        repeats.push(json!({
            "repeat": repeat,
            "launch_order": launch_order,
            "comparisons": pairs,
        }));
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
    let controls = controls(&by_repeat(&cells), options, cleanup_ok);
    let ok = controls
        .iter()
        .all(|check| check["ok"] == Value::Bool(true));
    let report = json!({
        "schema": SCHEMA,
        "claim": CLAIM,
        "ok": ok,
        "config": {
            "initial_transactions": options.initial_transactions,
            "offered_cycles": options.cycles,
            "ops_per_cycle": OPS_PER_CYCLE,
            "audit_rows": options.audit_rows,
            "audit_interval_us": options.audit_interval_us,
            "payload_bytes": options.payload_bytes,
            "initial_bytes": fixture.initial_bytes(),
            "entities": options.entities,
            "paced_interval_us": options.paced_interval_us,
            "seed": options.seed,
            "repeats": options.repeats,
            "max_wall_ms": options.max_wall_ms,
            "window_span_ns": options.window_span_ns(),
            "max_write_bytes": options.max_write_bytes,
            "max_client_ops": options.max_client_ops,
            "max_evidence_bytes": options.max_evidence_bytes,
            "cache_bytes": options.cache_bytes,
            "evidence": options.evidence,
            "base": options.base.display().to_string(),
            "input_digest": input_digest,
            "deadline_arithmetic": format!(
                "plan span {} ns = {} offered ops * {} us; --max-wall-ms {} bounds seeding, the foreground window and the oracle separately; an unset wall value is derived as max(seed allowance, 2*plan span, oracle allowance) + 30 s",
                options.window_span_ns(),
                options.offered_ops(),
                options.paced_interval_us,
                options.max_wall_ms
            ),
        },
        "cells": cells,
        "repeats": repeats,
        "comparisons": comparisons,
        "controls": controls,
        "method": {
            "foreground": "one process owns one writable Store and offers a fixed cycle of write, pinned latest point, bounded range page and durable feed page at wall-clock offer instants. Completion is product_call_end minus that offered instant, so a late call is measured rather than hidden.",
            "inline_lane": "the same AuditReader lease is driven inline between offers, with the same published-cut coalescing, PageLimits, minimum interval between page starts and progress fields as the product lane.",
            "separate_lane": "the reader is handed to qoredb::AuditLane, a single background worker. The foreground only publishes each committed cut; the lane coalesces cuts and audits toward the newest one.",
            "window_end": "the audit snapshot is the first action after the last handled foreground operation of the configured cycle window, before evidence flush, stop or oracle. After the snapshot no cut is published. A later stop() is recorded separately as post-stop evidence and is never credited.",
            "initial_debt": "both lanes start with audited_through 0 and the seeded cut as target, so the same initial audit debt is presented to each arm.",
            "audit_pages": "audit_page validates entity, history, effective-time and retry indexes against the authority. This is a bounded audit/scrub-style page walk, not a device scrub, and runs no compaction.",
            "p99": "p99 is over foreground client operations only. Audit pages, seeding, oracle verification and publish bookkeeping are not p99 samples. The p99 is not a production latency.",
            "telemetry": "each raw row records the offered, product-start and product-end monotonic stamps relative to the window epoch, so offered-to-end, offer-to-start queueing and the product call span are separable. A write row also binds the engine writer-acquire and durable-commit phases to its receipt sequence. No payload is recorded.",
            "audit_debt_age": "debt age is sampled at the window epoch, after every handled operation and at the frozen window end. The exact end age and the peak sampled age are discrete lower bounds, not a continuous maximum. Seed rows use the window epoch as origin; window rows use their own recorded verified ACK instant. A missing origin refuses eligibility rather than fabricating zero.",
            "unix_stamps": "window start/end SystemTime stamps are optional coarse diagnostics for aligning an external traced control; they are never the latency, sample or debt clock.",
            "oracle": "a lane-independent post-window oracle streams the full feed and verifies every request identity, entity, effective time, payload and store identity, compares the canonical input digest, checks every ACK sequence, walks every pinned latest point and the full bounded range, and walks the audit view totals.",
            "ranking": "descriptive only. A lane pair is comparable only when both cells are bounded, oracle-passing, error-free and share the repeat input digest. Wrong results, backlog or audit failure withhold comparison; p99 is not interpreted as production.",
            "counterbalance": "the four-cell launch order rotates with the repeat number, so four repeats place each arm once in each position. The true order is recorded.",
        },
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cache_control": "uncontrolled",
            "note": "OS page cache, filesystem allocation and prior runs are not flushed or isolated. Timings are descriptive observations, not cold-cache or device-level results.",
        },
        "limits": {
            "per_phase_wall_ms": options.max_wall_ms,
            "max_client_ops": options.max_client_ops,
            "max_write_bytes": options.max_write_bytes,
            "max_evidence_bytes": options.max_evidence_bytes,
            "estimated_peak_bytes": options.estimated_peak_bytes(),
            "estimated_peak_note": "arithmetic study bound over history, cache and fixed overhead; not physical disk use or device bytes",
            "disk": ROOT_BUDGET_NOTE,
            "cleanup_scope": "only roots, evidence files and the workspace captured by this invocation",
        },
        "not_measured": [
            "device-level I/O bytes and cgroup io counters",
            "cold cache, power loss or crash recovery selection",
            "network clients, concurrent readers or a second audit worker",
            "compaction, device scrub or full media audit",
            "production latency, throughput SLO or multi-PB capacity",
        ],
        "not_an_slo": true,
        "baseline": "synthetic bounded profile; not a device, SLO, production or multi-PB claim",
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

fn by_repeat(cells: &[Value]) -> Vec<Vec<&Value>> {
    let max = cells
        .iter()
        .filter_map(|cell| cell["repeat"].as_u64())
        .max()
        .map_or(0, |repeat| repeat as usize + 1);
    let mut grouped: Vec<Vec<&Value>> = vec![Vec::new(); max];
    for cell in cells {
        if let Some(repeat) = cell["repeat"].as_u64()
            && let Some(group) = grouped.get_mut(repeat as usize)
        {
            group.push(cell);
        }
    }
    grouped
}

fn compare_repeat(repeat: u32, cells: &BTreeMap<String, CellOutcome>) -> Vec<Value> {
    let mut pairs = Vec::new();
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        pairs.push(lane_pair(repeat, mode, cells));
    }
    for lane in [LaneKind::Inline, LaneKind::Separate] {
        pairs.push(mode_pair(repeat, lane, cells));
    }
    pairs
}

fn lane_pair(repeat: u32, mode: RecoveryMode, cells: &BTreeMap<String, CellOutcome>) -> Value {
    let inline = cells.get(&cell_name(mode, LaneKind::Inline));
    let separate = cells.get(&cell_name(mode, LaneKind::Separate));
    let name = format!("{}_inline_vs_separate", mode_name(mode));
    comparison(name, repeat, cells_named(inline, separate))
}

fn mode_pair(repeat: u32, lane: LaneKind, cells: &BTreeMap<String, CellOutcome>) -> Value {
    let scan = cells.get(&cell_name(RecoveryMode::Scan, lane));
    let allocator = cells.get(&cell_name(RecoveryMode::AllocatorSnapshot, lane));
    let name = format!("{}_scan_vs_allocator_snapshot", lane_name(lane));
    comparison(name, repeat, cells_named(scan, allocator))
}

fn cells_named<'a>(
    left: Option<&'a CellOutcome>,
    right: Option<&'a CellOutcome>,
) -> Option<(&'a CellOutcome, &'a CellOutcome)> {
    Some((left?, right?))
}

fn comparison(name: String, repeat: u32, pair: Option<(&CellOutcome, &CellOutcome)>) -> Value {
    let Some((left, right)) = pair else {
        return json!({
            "name": name,
            "repeat": repeat,
            "comparable": false,
            "withheld_reason": "a cell did not produce a report",
        });
    };
    let both_eligible = left.eligible && right.eligible;
    let digest_match = left.input_digest == right.input_digest;
    let comparable = both_eligible && digest_match;
    let left_label = left.value["lane"].as_str();
    let right_label = right.value["lane"].as_str();
    let left_lag = left.value["audit"]["lag"].as_u64();
    let right_lag = right.value["audit"]["lag"].as_u64();
    json!({
        "name": name,
        "repeat": repeat,
        "comparable": comparable,
        "digest_match": digest_match,
        "left": left.value["cell"],
        "right": right.value["cell"],
        "left_lane": left_label,
        "right_lane": right_label,
        "left_p99_ns": left.p99_ns,
        "right_p99_ns": right.p99_ns,
        "p99_gain_ns": match (left.p99_ns, right.p99_ns) {
            (Some(a), Some(b)) if a >= b => Some(a - b),
            _ => None,
        },
        "p99_ratio": match (left.p99_ns, right.p99_ns) {
            (Some(a), Some(b)) if a > 0 => Some(b as f64 / a as f64),
            _ => None,
        },
        "left_audit_lag": left_lag,
        "right_audit_lag": right_lag,
        "audit_lag_gain": match (left_lag, right_lag) {
            (Some(a), Some(b)) => Some(b as i64 - a as i64),
            _ => None,
        },
        "left_audit_pages": left.value["audit"]["pages"],
        "right_audit_pages": right.value["audit"]["pages"],
        "note": if comparable {
            "descriptive only; p99_gain_ns is left minus right and audit_lag_gain is right minus left. Not a production latency claim."
        } else {
            "comparison withheld; both reports remain in cells, but this pair is not ranked."
        },
    })
}

fn controls(repeats: &[Vec<&Value>], options: &Options, cleanup_ok: bool) -> Vec<Value> {
    let cells: Vec<&Value> = repeats.iter().flatten().copied().collect();
    let expected_cells = options.repeats as usize * CELLS.len();
    let all_present = cells.len() == expected_cells;
    let oracles = cells
        .iter()
        .all(|cell| cell["oracle_ok"] == Value::Bool(true));
    let bounded = cells
        .iter()
        .all(|cell| cell["bounded"] == Value::Bool(true));
    let eligible = cells
        .iter()
        .all(|cell| cell["eligible"] == Value::Bool(true));
    let no_errors = cells
        .iter()
        .all(|cell| cell["error_count"].as_u64() == Some(0));
    let targets = cells
        .iter()
        .all(|cell| cell["audit"]["target_head"].as_u64() == cell["final_head"].as_u64());
    let consistent = cells.iter().all(|cell| {
        cell["audit"]["audited_through"]
            .as_u64()
            .is_some_and(|through| {
                cell["final_head"]
                    .as_u64()
                    .is_some_and(|head| through <= head)
            })
    });
    let p99 = cells
        .iter()
        .all(|cell| cell["p99_ns"].as_u64().is_some_and(|p99| p99 > 0));
    let digests = repeats.iter().all(|group| {
        let mut digests = group
            .iter()
            .filter_map(|cell| cell["input_digest"].as_str())
            .collect::<Vec<_>>();
        digests.sort_unstable();
        digests.dedup();
        digests.len() <= 1
    });
    let roots = cells
        .iter()
        .all(|cell| cell.get("error").is_some() || cell["root_removed"] == Value::Bool(true));
    let guard = cells
        .iter()
        .all(|cell| cell["guard"] == super::ORACLE_GUARD);
    let evidence = cells.iter().all(|cell| {
        cell["evidence"]["enabled"] == Value::Bool(false)
            || cell["evidence"]["integrity_ok"] == Value::Bool(true)
    });
    let stats = cells.iter().all(|cell| {
        cell["client"]["samples_dropped"].as_u64() == Some(0)
            && cell["stats_uncapped"] == Value::Bool(true)
    });
    let timing = cells
        .iter()
        .all(|cell| cell["write_timing_complete"] == Value::Bool(true));
    let raw = cells.iter().all(|cell| {
        cell["raw_telemetry_ok"] == Value::Bool(true)
            && cell["client"]["telemetry"]["raw"]["rows"].as_u64()
                == cell["client"]["telemetry"]["raw"]["expected_rows"].as_u64()
            && cell["client"]["telemetry"]["raw"]["rows"].as_u64() == cell["completed_ops"].as_u64()
    });
    let debt = cells.iter().all(|cell| {
        cell["audit"]["debt_age_valid"] == Value::Bool(true)
            && cell["client"]["telemetry"]["audit_sampling"]["samples"]
                .as_u64()
                .zip(cell["completed_ops"].as_u64())
                .is_some_and(|(samples, completed)| samples >= completed.saturating_add(2))
    });
    vec![
        check(
            "all_cells_present",
            all_present,
            "a cell disappeared from the matrix",
        ),
        check(
            "all_oracles_pass",
            oracles,
            "a lane-independent oracle failed",
        ),
        check(
            "all_cells_bounded",
            bounded,
            "a cell exceeded its declared caps",
        ),
        check("all_cells_eligible", eligible, "a cell failed eligibility"),
        check(
            "zero_client_or_audit_errors",
            no_errors,
            "a cell recorded an error",
        ),
        check(
            "audit_target_reached_final_head",
            targets,
            "the actual window-end audit target is behind the resulting final head",
        ),
        check(
            "audit_progress_within_head",
            consistent,
            "audited_through exceeds the resulting head",
        ),
        check("p99_recorded", p99, "a cell produced no p99 samples"),
        check(
            "input_digest_matched_within_repeat",
            digests,
            "cells in a repeat did not share one input digest",
        ),
        check(
            "cell_roots_removed_or_reported",
            roots,
            "a measured cell root was not removed",
        ),
        check(
            "oracle_guard_matches",
            guard,
            "a cell did not carry the qoredb-audit-oracle/v1 guard",
        ),
        check(
            "evidence_rows_uncapped",
            evidence,
            "evidence rows were capped, dropped, errored or mismatched the attempted operation count",
        ),
        check(
            "in_memory_stats_uncapped",
            stats,
            "a latency sample series dropped samples",
        ),
        check(
            "write_timing_complete",
            timing,
            "a successful write lacked writer-acquire or durable-commit timing",
        ),
        check(
            "raw_telemetry_one_row_per_attempt",
            raw,
            "raw telemetry rows did not match attempted operations or carried malformed stamps",
        ),
        check(
            "debt_age_geometry",
            debt,
            "sampled audit debt was missing, malformed or did not cover every completed operation",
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
