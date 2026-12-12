//! Controlled durable-write diagnostic with an audit-off negative control.
//!
//! Six arms per repeat: both recovery modes crossed with inline, separate and
//! off. The off arm takes no `AuditReader` lease and runs no audit page or
//! worker in the measured window. It records the same monotonically published
//! committed cuts, keeps the audit cursor at zero, samples the resulting debt
//! and runs the same post-window oracle after measurement. The report is a
//! distinct `qoredb-write-study/v1` schema and is never promotion-eligible.

use std::collections::BTreeMap;
use std::io::Write;

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use super::diag_controls::controls;
use super::options::{Options, ROOT_BUDGET_NOTE};
use super::runner::{self, CellOutcome, CellSpec};
use super::workspace::Workspace;
use super::{CLAIM, DIAG_SCHEMA, LaneKind, OPS_PER_CYCLE, Result, cell_name, lane_name, mode_name};

const GROUPS: [[(RecoveryMode, LaneKind); 2]; 3] = [
    [
        (RecoveryMode::Scan, LaneKind::Inline),
        (RecoveryMode::AllocatorSnapshot, LaneKind::Inline),
    ],
    [
        (RecoveryMode::Scan, LaneKind::Separate),
        (RecoveryMode::AllocatorSnapshot, LaneKind::Separate),
    ],
    [
        (RecoveryMode::Scan, LaneKind::Off),
        (RecoveryMode::AllocatorSnapshot, LaneKind::Off),
    ],
];

/// Lane groups rotate by repeat modulo 3; mode order swaps inside each pair on
/// odd repeats.
pub fn order(repeat: u32) -> Vec<(RecoveryMode, LaneKind)> {
    let shift = (repeat % 3) as usize;
    let swap = repeat % 2 == 1;
    let mut order = Vec::with_capacity(6);
    for index in 0..3 {
        let group = GROUPS[(index + shift) % 3];
        if swap {
            order.push(group[1]);
            order.push(group[0]);
        } else {
            order.push(group[0]);
            order.push(group[1]);
        }
    }
    order
}

pub fn run(options: &Options, out: &mut dyn Write) -> Result<bool> {
    let mut workspace = Workspace::create(&options.base, "write-diagnostic")?;
    let fixture = options.fixture()?;
    let input_digest = fixture.input_digest()?;
    let mut cells = Vec::with_capacity(options.repeats as usize * 6);
    let mut repeats = Vec::with_capacity(options.repeats as usize);
    let mut comparisons = Vec::new();
    for repeat in 0..options.repeats {
        let mut launch_order = Vec::new();
        let mut by_name: BTreeMap<String, CellOutcome> = BTreeMap::new();
        for (launch_index, (mode, lane)) in order(repeat).into_iter().enumerate() {
            let name = cell_name(mode, lane);
            let spec = CellSpec {
                mode,
                lane,
                repeat,
                launch_index,
                label: name.clone(),
                load: None,
            };
            let mut outcome = runner::run(&mut workspace, options, &fixture, &input_digest, &spec);
            if let Some(object) = outcome.value.as_object_mut() {
                object.insert("promotion_eligible".into(), json!(false));
                object.insert("maintenance_equivalent".into(), json!(false));
                object.insert("rankable".into(), json!(false));
            }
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
            "non_rankable": true,
            "comparisons": pairs,
        }));
    }

    let (cleanup, cleanup_ok) = cleanup_report(&workspace, options);
    let controls = controls(&cells, options, cleanup_ok, &comparisons);
    let ok = controls
        .iter()
        .all(|check| check["ok"] == Value::Bool(true));
    let report = json!({
        "schema": DIAG_SCHEMA,
        "claim": CLAIM,
        "ok": ok,
        "promotion_eligible": false,
        "maintenance_equivalent": false,
        "rankable": false,
        "gate": {
            "production_gate_admissible": false,
            "reason": "write diagnostic: audit-off is a negative control, not equivalent maintenance; this schema is not a production gate input",
        },
        "diagnostic": {
            "kind": "controlled_durable_write",
            "negative_control": "audit_off",
            "control_arms": ["scan_off", "allocator_snapshot_off"],
            "write_phases": ["writer_acquire", "durable_commit"],
            "off_contract": "no AuditReader lease, audit page or worker in the measured window; published committed cuts are observed monotonically with audited_through, pages, events, decoded bytes and service at zero; debt is sampled from target and cursor",
            "same_oracle": "every arm, including off, runs the same post-window lane-independent oracle after measurement",
            "non_promotion": "no-audit is never accepted as equivalent maintenance and is never passed to a production gate",
            "maintenance_equivalent": false,
        },
        "config": {
            "write_diagnostic": true,
            "control_arm": "audit_off",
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
            "expected_cells": options.repeats as usize * 6,
            "deadline_arithmetic": format!(
                "plan span {} ns = {} offered ops * {} us; --max-wall-ms {} bounds seeding, the foreground window and the oracle separately",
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
            "foreground": "one process owns one writable Store and offers a fixed cycle of write, pinned latest point, bounded range page and durable feed page at wall-clock offer instants. Completion is product_call_end minus that offered instant.",
            "inline_lane": "the same AuditReader lease is driven inline between offers with the product lane's coalescing, PageLimits and minimum page-start interval.",
            "separate_lane": "the reader is handed to qoredb::AuditLane, one background worker; the foreground only publishes each committed cut.",
            "off_control": "no reader, page or worker in the measured window. The arm only records monotonically published committed cuts; audited_through, pages, events, decoded bytes and service stay zero and the cursor never advances.",
            "window_end": "the audit snapshot is the first action after the last handled foreground operation, before evidence flush, stop or oracle. Post-stop and oracle work are never credited.",
            "initial_debt": "all arms start at audited_through 0 with the seeded cut as target. Off keeps that cursor at zero, so the whole target remains unverified and is fully sampled.",
            "p99": "p99 is recorded descriptively but never ranked; this diagnostic does not accept a latency win.",
            "telemetry": "raw rows preserve offered/product-start/product-end and audit-sample monotonic stamps, queue/product/completion classes and write phase-to-receipt joins. No payload is recorded.",
            "audit_debt_age": "debt is sampled at the epoch, after every handled operation and at the frozen end. Seed rows use the epoch origin and window rows their verified ACK instant; a missing origin refuses work validity.",
            "oracle": "the same lane-independent post-window oracle runs for every arm, including off, and is not credited to the measured window.",
            "counterbalance": "lane groups rotate by repeat modulo 3 and mode order swaps inside each pair on odd repeats. The observed order is recorded.",
            "unix_stamps": "window start/end SystemTime stamps and their span uncertainty are coarse diagnostics only; the horizon, ACK, samples and debt use the monotonic Instant clock.",
            "non_promotion": "the diagnostic reports work and oracle validity only. It is not rankable, not promotion-eligible and not a production maintenance equivalence.",
        },
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cache_control": "uncontrolled",
            "note": "OS page cache, filesystem allocation and prior runs are not flushed or isolated. Timings are descriptive observations.",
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
            "production latency, throughput SLO or multi-PB capacity",
            "audit-off maintenance equivalence or any production promotion",
            "compaction, device scrub or full media audit",
        ],
        "not_an_slo": true,
        "baseline": "synthetic bounded write diagnostic; not a device, SLO, production, maintenance or multi-PB claim",
        "cleanup": cleanup,
    });
    write_report(options, out, &report)?;
    Ok(ok)
}

fn compare_repeat(repeat: u32, cells: &BTreeMap<String, CellOutcome>) -> Vec<Value> {
    let mut pairs = Vec::new();
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for (left, right) in [
            (LaneKind::Inline, LaneKind::Separate),
            (LaneKind::Inline, LaneKind::Off),
            (LaneKind::Separate, LaneKind::Off),
        ] {
            let left_name = cell_name(mode, left);
            let right_name = cell_name(mode, right);
            let left_p99 = cells.get(&left_name).and_then(|cell| cell.p99_ns);
            let right_p99 = cells.get(&right_name).and_then(|cell| cell.p99_ns);
            pairs.push(json!({
                "name": format!("{}_{}_vs_{}", mode_name(mode), lane_name(left), lane_name(right)),
                "repeat": repeat,
                "comparable": false,
                "rankable": false,
                "left": left_name,
                "right": right_name,
                "left_p99_ns": left_p99,
                "right_p99_ns": right_p99,
                "control": left == LaneKind::Off || right == LaneKind::Off,
                "withheld_reason": "write diagnostic: p99 is not ranked and audit-off is a negative control, not maintenance equivalence",
            }));
        }
    }
    pairs
}

fn cleanup_report(workspace: &Workspace, options: &Options) -> (Value, bool) {
    if options.cleanup {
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
    }
}

fn write_report(options: &Options, out: &mut dyn Write, report: &Value) -> Result<()> {
    if options.pretty {
        let text = serde_json::to_string_pretty(report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out, "{text}").map_err(|error| error.to_string())?;
    } else {
        serde_json::to_writer(&mut *out, report)
            .map_err(|error| format!("encode report: {error}"))?;
        writeln!(out).map_err(|error| error.to_string())?;
    }
    out.flush().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(order: &[(RecoveryMode, LaneKind)]) -> Vec<String> {
        order
            .iter()
            .map(|(mode, lane)| cell_name(*mode, *lane))
            .collect()
    }

    #[test]
    fn counterbalance_rotates_groups_and_swaps_modes() {
        assert_eq!(
            names(&order(0)),
            [
                "scan_inline",
                "allocator_snapshot_inline",
                "scan_separate",
                "allocator_snapshot_separate",
                "scan_off",
                "allocator_snapshot_off",
            ]
        );
        assert_eq!(
            names(&order(1)),
            [
                "allocator_snapshot_separate",
                "scan_separate",
                "allocator_snapshot_off",
                "scan_off",
                "allocator_snapshot_inline",
                "scan_inline",
            ]
        );
        assert_eq!(
            names(&order(2)),
            [
                "scan_off",
                "allocator_snapshot_off",
                "scan_inline",
                "allocator_snapshot_inline",
                "scan_separate",
                "allocator_snapshot_separate",
            ]
        );
        assert_eq!(
            names(&order(3)),
            [
                "allocator_snapshot_inline",
                "scan_inline",
                "allocator_snapshot_separate",
                "scan_separate",
                "allocator_snapshot_off",
                "scan_off",
            ]
        );
    }
}
