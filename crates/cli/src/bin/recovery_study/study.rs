//! Matched study orchestration: runs every variant, applies controls, ranks only
//! matched eligible pairs, and emits one descriptive JSON report.

use std::io::Write;
use std::path::Path;

use qoredb::{RecoveryMode, StoreOptions};
use serde_json::{Value, json};

use super::child::Behavior;
use super::controls::Controls;
use super::options::{Options, ROOT_BUDGET_BYTES};
use super::oracle;
use super::report::{median, ratio};
use super::root::Workspace;
use super::runner;
use super::workload::Spec;
use super::{Result, mode_name};

struct Variant {
    eligible: bool,
    open_total_ns: Option<u64>,
    handshake_ms: u64,
    value: Value,
}

pub fn run(options: &Options, out: &mut dyn Write) -> Result<bool> {
    let mut workspace = Workspace::create(&options.base, "matched")?;
    let executable = workspace.stage_executable()?;
    let mut controls = Controls::default();
    let mut sizes = Vec::new();

    for mib in &options.sizes_mib {
        let spec = Spec::from_mib(*mib, options.batches, options.entities, options.seed)?;
        let mut repeats = Vec::new();
        let mut size_variants: Vec<Variant> = Vec::new();
        let mut pair_ranks = 0u64;
        for repeat in 0..options.repeats {
            let order = if repeat.is_multiple_of(2) {
                [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot]
            } else {
                [RecoveryMode::AllocatorSnapshot, RecoveryMode::Scan]
            };
            let mut launch = |behavior: Behavior| -> Result<Vec<(RecoveryMode, Variant)>> {
                let mut pairs = Vec::with_capacity(2);
                for mode in order {
                    pairs.push((
                        mode,
                        variant(
                            &mut workspace,
                            &executable,
                            &spec,
                            Case {
                                mode,
                                behavior,
                                repeat,
                            },
                            options.handshake_timeout_ms,
                            &mut controls,
                        )?,
                    ));
                }
                Ok(pairs)
            };
            let mut clean = launch(Behavior::Clean)?;
            let mut kill = launch(Behavior::Kill)?;
            let mut staging = launch(Behavior::Staging)?;
            let launch_order = json!({
                "clean": clean.iter().map(|(mode, _)| mode_name(*mode)).collect::<Vec<_>>(),
                "kill": kill.iter().map(|(mode, _)| mode_name(*mode)).collect::<Vec<_>>(),
                "staging": staging.iter().map(|(mode, _)| mode_name(*mode)).collect::<Vec<_>>(),
                "note": "mode launch order alternates by repeat inside each phase; each variant also carries a stable name",
            });
            let mut variants = Vec::with_capacity(6);
            variants.extend(clean.iter().map(|(_, variant)| variant.value.clone()));
            variants.extend(kill.iter().map(|(_, variant)| variant.value.clone()));
            variants.extend(staging.iter().map(|(_, variant)| variant.value.clone()));
            let scan_clean = take_variant(&mut clean, RecoveryMode::Scan);
            let quick_clean = take_variant(&mut clean, RecoveryMode::AllocatorSnapshot);
            let scan_kill = take_variant(&mut kill, RecoveryMode::Scan);
            let quick_kill = take_variant(&mut kill, RecoveryMode::AllocatorSnapshot);
            let scan_staging = take_variant(&mut staging, RecoveryMode::Scan);
            let quick_staging = take_variant(&mut staging, RecoveryMode::AllocatorSnapshot);

            let comparison = compare(
                &scan_kill,
                &quick_kill,
                &scan_clean,
                &quick_clean,
                &scan_staging,
                &quick_staging,
            );
            if comparison["eligible"] == Value::Bool(true) {
                pair_ranks += 1;
            }
            repeats.push(json!({
                "repeat": repeat,
                "launch_order": launch_order,
                "cut": {
                    "logical_payload_bytes": spec.logical_bytes,
                    "batch_count": spec.batch_count,
                    "committed_head": spec.batch_count,
                    "committed_events": spec.batch_count,
                },
                "variants": variants,
                "comparison": comparison,
            }));
            size_variants.extend([
                scan_clean,
                quick_clean,
                scan_kill,
                quick_kill,
                scan_staging,
                quick_staging,
            ]);
        }
        sizes.push(json!({
            "mib": mib,
            "logical_bytes": spec.logical_bytes,
            "spec": {
                "batch_count": spec.batch_count,
                "entities": spec.entities,
                "seed": spec.seed,
                "logical_bytes": spec.logical_bytes,
            },
            "repeats": repeats,
            "summary": summarize(&size_variants, *mib, options.repeats, pair_ranks),
        }));
    }

    let checks = controls.checks();
    let ok = checks.iter().all(|check| check["ok"] == Value::Bool(true));
    let cleanup = if options.cleanup {
        Some(workspace.cleanup())
    } else {
        None
    };
    let cleanup_json = match cleanup {
        Some(report) => json!({
            "requested": true,
            "removed_roots": report.removed_roots,
            "removed_child_executable": report.removed_executable,
            "root_dirs_removed": report.root_dirs_removed,
            "workspace_removed": report.workspace_removed,
            "preserved": report.preserved,
            "refused": report.refused,
        }),
        None => json!({
            "requested": false,
            "reason": "roots and staged child executable retained; pass --cleanup to remove only identities created by this invocation",
        }),
    };
    let report = json!({
        "study": "qoredb-matched-recovery",
        "claim": "none",
        "baseline": "not qualified; this study makes no multi-PB capacity, throughput SLO or device-cause claim",
        "not_an_slo": true,
        "environment": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cache_control": "uncontrolled",
            "note": "OS page cache, prior study runs and filesystem allocation are not flushed or isolated. Timings are descriptive observations, not cold-cache or device-level results.",
        },
        "method": {
            "matched": "Each repeat uses one fixed Spec (seed, entities, batch count, exact logical byte target, request IDs and payload bytes) for both recovery modes. Child processes create fresh roots directly; existing roots are refused.",
            "clean": "The child commits the workload, flushes a handshake, then cleanly drops the store and exits.",
            "sigkill": "The child commits the workload, flushes a handshake after the final receipt and holds the store writer while parking. The parent sends SIGKILL. No clean drop or reopen occurs between the final commit and SIGKILL.",
            "staging": "The child commits the workload, cleanly drops and reopens (loading the snapshot written by the clean close), then starts a new write transaction and blocks inside compression encoding after staging but before commit. The parent sends SIGKILL. This negative control records the fresh-prefix snapshot window.",
            "ack": "The engine's Store::commit path is unchanged: immediate durability and two-phase commit. The handshake is only emitted after Store::commit returns; the study adds no implicit acknowledgement.",
            "full_repair_callback": "The pinned redb 4.4.0 starts the full-repair callback at progress 0 before scanning. A callback count above zero means the backend entered full repair; it does not count repaired pages and zero is not proof of no I/O or no power-loss effect.",
        },
        "workload": {
            "batch_count": options.batches,
            "entities": options.entities,
            "seed": options.seed,
            "mutations_per_batch": 1,
            "payload": "wide printable ASCII alphabet with exact byte targets; not a repeated literal, and normally rejected by the engine's real compression-savings rule",
            "sizes_mib": options.sizes_mib,
            "payload_bytes_per_batch": options.sizes_mib.iter().map(|mib| mib * 1024 * 1024 / options.batches).collect::<Vec<_>>(),
        },
        "repeat_order": (0..options.repeats).collect::<Vec<_>>(),
        "limits": {
            "per_case_handshake_timeout_ms": options.handshake_timeout_ms,
            "per_case_child_wait_timeout_ms": options.handshake_timeout_ms,
            "note": "The timeout applies separately to each child handshake and each bounded child wait; it is not a whole-study deadline.",
            "retained_root_budget_bytes": ROOT_BUDGET_BYTES,
            "cleanup_scope": "only store roots and the staged child executable captured by this invocation",
        },
        "sizes": sizes,
        "controls": controls.summary(),
        "checks": checks,
        "ok": ok,
        "cleanup": cleanup_json,
        "roots_base": options.base.display().to_string(),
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

#[derive(Clone, Copy)]
struct Case {
    mode: RecoveryMode,
    behavior: Behavior,
    repeat: u32,
}

fn variant(
    workspace: &mut Workspace,
    executable: &Path,
    spec: &Spec,
    case: Case,
    timeout_ms: u64,
    controls: &mut Controls,
) -> Result<Variant> {
    let label = format!("{}MiB", spec.logical_bytes / (1024 * 1024));
    let root = workspace.root_path(
        &label,
        case.repeat,
        mode_name(case.mode),
        case.behavior.name(),
    );
    let outcome = match runner::execute(
        executable,
        &root,
        case.mode,
        case.behavior,
        spec,
        timeout_ms,
    ) {
        Ok(outcome) => outcome,
        Err(error) => {
            let _ = register_if_present(workspace, &root, &label);
            controls.record_error();
            return Ok(Variant {
                eligible: false,
                open_total_ns: None,
                handshake_ms: 0,
                value: json!({
                    "name": format!("{}_{}", mode_name(case.mode), case.behavior.name()),
                    "mode": mode_name(case.mode),
                    "behavior": case.behavior.name(),
                    "root": root.display().to_string(),
                    "eligible": false,
                    "error": error,
                }),
            });
        }
    };
    workspace.register(root.clone(), &label)?;
    let file = runner::file_stats(&root)?;
    let (mut store, open) = runner::reopen(&root, StoreOptions::default())?;
    let info = store
        .info()
        .map_err(|error| format!("variant info: {error}"))?;
    let callbacks = open["full_repair_callbacks"].as_u64();
    let open_total_ns = open["backend_plus_schema_ns"].as_u64();
    let mode_ok = info.recovery_mode == case.mode;
    let signal_ok = if case.behavior == Behavior::Clean {
        outcome.exit_success
    } else {
        outcome.exit_signal == Some(9)
    };
    let bounded = outcome.handshake_ms <= timeout_ms;
    let oracle = oracle::verify(&mut store, spec)?;
    let oracle_value = json!({
        "ok": oracle.ok,
        "recovered_head": oracle.recovered_head,
        "recovered_events": oracle.recovered_events,
        "expected_digest": oracle.expected_digest,
        "observed_digest": oracle.observed_digest,
        "feed_transactions": oracle.feed_transactions,
        "feed_events": oracle.feed_events,
        "audit_transactions": oracle.audit_transactions,
        "audit_events": oracle.audit_events,
        "audit_logical_payload_bytes": oracle.audit_logical_payload_bytes,
        "retry_sequence": oracle.retry_sequence,
        "retry_events": oracle.retry_events,
        "probe_sequence": oracle.probe_sequence,
        "checks": oracle.checks,
    });
    let callback_ok = match case.behavior {
        Behavior::Clean | Behavior::Staging => callbacks == Some(0),
        Behavior::Kill if case.mode == RecoveryMode::Scan => {
            callbacks.is_some_and(|count| count > 0)
        }
        Behavior::Kill => callbacks == Some(0),
    };
    let eligible = oracle.ok && callback_ok && signal_ok && bounded && mode_ok;
    controls.record(
        case.mode,
        case.behavior,
        callbacks,
        super::controls::Flags {
            mode_ok,
            signal_ok,
            oracle_ok: oracle.ok,
            bounded,
        },
    );
    let after_info = store
        .info()
        .map_err(|error| format!("variant post info: {error}"))?;
    let value = json!({
        "name": format!("{}_{}", mode_name(case.mode), case.behavior.name()),
        "mode": mode_name(case.mode),
        "behavior": case.behavior.name(),
        "root": root.display().to_string(),
        "eligible": eligible,
        "fault_window": outcome.handshake["fault_window"],
        "handoff": {
            "handshake_ms": outcome.handshake_ms,
            "kill_and_wait_us": outcome.kill_latency_us,
            "exit_success": outcome.exit_success,
            "exit_signal": outcome.exit_signal,
            "stderr": outcome.stderr,
            "bounded": bounded,
            "deadline_ms": timeout_ms,
        },
        "write_ns": outcome.handshake["write_ns"],
        "proc_io": outcome.handshake["proc_io"],
        "open": open,
        "file": file,
        "recovered_cut": {"head": info.head, "events": info.events},
        "store": {
            "recovery_mode": info.recovery_mode,
            "head_before_oracle": info.head,
            "events_before_oracle": info.events,
            "logical_payload_bytes": info.logical_payload_bytes,
            "stored_frame_bytes": info.stored_frame_bytes,
            "head_after_oracle_probe": after_info.head,
        },
        "logical_vs_physical": {
            "logical_payload_bytes": info.logical_payload_bytes,
            "stored_frame_bytes": info.stored_frame_bytes,
            "file_len_bytes": file["file_len_bytes"],
            "file_allocated_bytes": file["file_allocated_bytes"],
            "stored_bytes_per_logical_byte": ratio(info.stored_frame_bytes, info.logical_payload_bytes),
            "allocated_bytes_per_logical_byte": ratio(file["file_allocated_bytes"].as_u64().unwrap_or(0), info.logical_payload_bytes),
            "note": "logical payload is not allocated or device bytes; stored frames are engine bytes; file length and st_blocks are filesystem views. No space-amplification claim is made.",
        },
        "oracle": oracle_value,
        "controls": {
            "repair_callback": callbacks,
            "repair_callback_expected": callback_ok,
            "signal_or_clean_exit": signal_ok,
            "handshake_bounded": bounded,
            "recovery_mode_persisted": mode_ok,
            "oracle": oracle.ok,
        },
    });
    Ok(Variant {
        eligible,
        open_total_ns,
        handshake_ms: outcome.handshake_ms,
        value,
    })
}

fn take_variant(pairs: &mut Vec<(RecoveryMode, Variant)>, mode: RecoveryMode) -> Variant {
    let index = pairs
        .iter()
        .position(|(candidate, _)| *candidate == mode)
        .expect("each phase launches both recovery modes");
    pairs.swap_remove(index).1
}

fn register_if_present(workspace: &mut Workspace, root: &Path, label: &str) -> Result<()> {
    if root.symlink_metadata().is_ok() {
        workspace.register(root.to_path_buf(), label)?;
    }
    Ok(())
}

fn compare(
    scan_kill: &Variant,
    quick_kill: &Variant,
    scan_clean: &Variant,
    quick_clean: &Variant,
    scan_staging: &Variant,
    quick_staging: &Variant,
) -> Value {
    let eligible = scan_kill.eligible
        && quick_kill.eligible
        && scan_clean.eligible
        && quick_clean.eligible
        && scan_staging.eligible
        && quick_staging.eligible;
    if !eligible {
        return json!({
            "eligible": false,
            "rank": Value::Null,
            "withheld_reason": "a correctness or recovery-control check failed; mismatches are not ranked",
        });
    }
    let scan_ns = scan_kill.open_total_ns.unwrap_or(u64::MAX);
    let quick_ns = quick_kill.open_total_ns.unwrap_or(u64::MAX);
    json!({
        "eligible": true,
        "basis": "SIGKILL reopen backend_plus_schema_ns; lower is faster and descriptive only",
        "scan_kill_open_ns": scan_ns,
        "allocator_snapshot_kill_open_ns": quick_ns,
        "scan_clean_open_ns": scan_clean.open_total_ns,
        "allocator_snapshot_clean_open_ns": quick_clean.open_total_ns,
        "faster": if scan_ns == quick_ns { "tie" } else if scan_ns < quick_ns { "scan" } else { "allocator_snapshot" },
        "delta_ns": if scan_ns == quick_ns { 0 } else { scan_ns.abs_diff(quick_ns) },
    })
}

#[cfg(test)]
mod tests;
fn summarize(all: &[Variant], mib: u64, repeats: u32, eligible_pairs: u64) -> Value {
    let mut groups: Vec<(&'static str, &'static str, Vec<u64>)> = Vec::new();
    for (mode, behavior) in [
        ("scan", "clean"),
        ("allocator_snapshot", "clean"),
        ("scan", "kill"),
        ("allocator_snapshot", "kill"),
        ("scan", "staging"),
        ("allocator_snapshot", "staging"),
    ] {
        let values = all
            .iter()
            .filter(|variant| {
                variant.value["mode"] == mode && variant.value["behavior"] == behavior
            })
            .filter(|variant| variant.eligible)
            .filter_map(|variant| variant.open_total_ns)
            .collect();
        groups.push((mode, behavior, values));
    }
    let lookup = |mode: &str, behavior: &str| -> Option<u64> {
        groups
            .iter()
            .find(|(m, b, _)| *m == mode && *b == behavior)
            .and_then(|(_, _, values)| median(values))
    };
    let scan_kill = lookup("scan", "kill");
    let quick_kill = lookup("allocator_snapshot", "kill");
    let rank = if eligible_pairs == u64::from(repeats) {
        match (scan_kill, quick_kill) {
            (Some(scan), Some(quick)) if scan < quick => Some("scan"),
            (Some(scan), Some(quick)) if quick < scan => Some("allocator_snapshot"),
            (Some(_), Some(_)) => Some("tie"),
            _ => None,
        }
    } else {
        None
    };
    let mut groups_json = serde_json::Map::new();
    for (mode, behavior, values) in groups {
        groups_json.insert(
            format!("{mode}_{behavior}"),
            json!({
                "count": values.len(),
                "median_open_ns": median(&values),
                "median_handshake_ms": median(
                    &all.iter()
                        .filter(|variant| variant.value["mode"] == mode && variant.value["behavior"] == behavior)
                        .filter(|variant| variant.eligible)
                        .map(|variant| variant.handshake_ms)
                        .collect::<Vec<_>>()
                ),
            }),
        );
    }
    json!({
        "logical_mib": mib,
        "eligible_repeat_pairs": eligible_pairs,
        "repeats": repeats,
        "groups": groups_json,
        "rank": {
            "value": rank,
            "basis": "medians of SIGKILL reopen backend_plus_schema_ns across eligible repeats",
            "withheld": rank.is_none(),
            "reason": if rank.is_none() {
                Some("not every repeat pair passed correctness and recovery controls")
            } else {
                None
            },
        },
        "claim": "none",
    })
}
