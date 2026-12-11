//! Cell setup, seeding, measured execution, oracle and report assembly.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use qoredb::{RecoveryMode, Store, StoreOptions};
use serde_json::{Value, json};

use super::evidence::Evidence;
use super::exec::Executor;
use super::fixture::Fixture;
use super::model::Model;
use super::options::Options;
use super::stats::{DEFAULT_SAMPLE_CAP, Latency};
use super::workspace::Workspace;
use super::{
    CLASS_COUNT, Result, SLOT_FEED, SLOT_LATEST, SLOT_PIN, SLOT_RANGE, SLOT_TEMPORAL, SLOT_WRITE,
    cell_name, elapsed_ns, maintenance_name, mode_name, oracle,
};

pub struct CellSpec {
    pub mode: RecoveryMode,
    pub maintenance: bool,
    pub repeat: u32,
    pub launch_index: usize,
}

pub struct CellRun {
    pub value: Value,
    pub eligible: bool,
    pub correctness_ok: bool,
    pub goals_met: bool,
    pub bounded: bool,
    pub throughput: Option<f64>,
    pub p99_completion_ns: Option<u64>,
    pub refusals: u64,
}

pub fn run(workspace: &mut Workspace, options: &Options, spec: CellSpec) -> Result<CellRun> {
    let cell = cell_name(spec.mode, spec.maintenance);
    let fixture = options.fixture()?;
    let root = workspace.root_path(spec.repeat, &cell);
    if fs::symlink_metadata(&root).is_ok() {
        return Err(format!(
            "refusing existing cell root {}; each cell creates a fresh store",
            root.display()
        ));
    }
    let store_options = StoreOptions {
        cache_bytes: options.cache_bytes,
    };
    let mut store = Store::create_with_recovery(&root, store_options, spec.mode)
        .map_err(|error| format!("create fresh store {}: {error}", root.display()))?;
    workspace.register_root(&root, &cell)?;

    let built = run_cell(
        workspace, options, &spec, &cell, &fixture, &root, &mut store,
    );
    drop(store);
    let removal = workspace.remove_root(&root);
    match (built, removal) {
        (Ok(mut cell_run), Ok(())) => {
            if let Some(object) = cell_run.value.as_object_mut() {
                object.insert("root_removed".into(), json!(true));
            }
            Ok(cell_run)
        }
        (Ok(mut cell_run), Err(error)) => {
            if let Some(object) = cell_run.value.as_object_mut() {
                object.insert("root_removed".into(), json!(false));
                object.insert("root_preservation".into(), json!(error));
            }
            Ok(cell_run)
        }
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(removal)) => Err(format!("{error}; root removal failed: {removal}")),
    }
}

fn run_cell(
    workspace: &mut Workspace,
    options: &Options,
    spec: &CellSpec,
    cell: &str,
    fixture: &Fixture,
    root: &Path,
    store: &mut Store,
) -> Result<CellRun> {
    let seed_started = Instant::now();
    let info = store
        .info()
        .map_err(|error| format!("fresh store info: {error}"))?;
    let store_id = info.store_id;
    let mut seed_latency = Latency::new(DEFAULT_SAMPLE_CAP);
    let seed_deadline = Duration::from_millis(options.max_wall_ms);
    for sequence in 1..=fixture.initial_batches {
        if seed_started.elapsed() >= seed_deadline {
            return Err(format!(
                "seeding exceeded the {} ms cell wall bound at commit {sequence}",
                options.max_wall_ms
            ));
        }
        let request = fixture.initial_request(sequence);
        let started = Instant::now();
        let receipt = store
            .commit(&request)
            .map_err(|error| format!("seed commit {sequence}: {error}"))?;
        seed_latency.record(0, elapsed_ns(started));
        if receipt.sequence != sequence || receipt.events != 1 || receipt.store_id != store_id {
            return Err(format!(
                "seed receipt {sequence}: sequence {} events {} store mismatch",
                receipt.sequence, receipt.events
            ));
        }
    }
    let seed_wall_ns = elapsed_ns(seed_started);

    let model = Model::new(fixture.clone());
    let evidence = if options.evidence {
        let name = format!("evidence-repeat{}-{cell}.ndjson", spec.repeat);
        let (path, file) = workspace.create_evidence(&name)?;
        Some(Evidence::new(path, file, options.max_evidence_bytes))
    } else {
        None
    };
    let mut executor = Executor::new(
        options.clone(),
        cell.to_string(),
        spec.repeat,
        spec.maintenance,
        model,
        store_id,
        evidence,
    );
    let drive_started = Instant::now();
    executor.drive(store)?;
    let window_wall_ns = elapsed_ns(drive_started);
    let evidence_report = executor.finish_evidence();

    let info_after = store
        .info()
        .map_err(|error| format!("post-load info: {error}"))?;
    let file = file_stats(root)?;
    let oracle = oracle::verify(
        store,
        executor.model(),
        spec.mode,
        executor.committed().0,
        executor.committed().1,
    )?;
    let final_info = store
        .info()
        .map_err(|error| format!("post-oracle info: {error}"))?;

    let counts = executor.counters();
    let audit = executor.audit();
    let mismatch_total = audit.latest_mismatch
        + audit.temporal_mismatch
        + audit.range_mismatch
        + audit.feed_mismatch
        + audit.identity_mismatch;
    let accounting_ok = executor.accounting_ok();
    let (committed_writes, committed_bytes) = executor.committed();
    let goals = Goals::new(options, spec, &executor);
    let correctness_ok = oracle.ok && mismatch_total == 0 && accounting_ok;
    let bounded = !executor.wall_hit;
    let eligible = correctness_ok && goals.met && bounded && executor.stop().is_none();
    let throughput = throughput(&executor, &counts);
    let refusals = counts
        .iter()
        .flat_map(|segment| segment.iter())
        .map(|counts| counts.refused)
        .sum();
    let p99_completion_ns = executor.p99_paced_completion();

    let budget = json!({
        "max_wall_ms": options.max_wall_ms,
        "max_backlog_ops": options.max_backlog,
        "max_write_bytes": options.max_write_bytes,
        "max_evidence_bytes": options.max_evidence_bytes,
        "sample_cap_per_series": DEFAULT_SAMPLE_CAP,
    });
    let value = json!({
        "name": cell,
        "mode": mode_name(spec.mode),
        "maintenance": maintenance_name(spec.maintenance),
        "repeat": spec.repeat,
        "launch_index": spec.launch_index,
        "eligible": eligible,
        "correctness_ok": correctness_ok,
        "goals_met": goals.met,
        "bounded": bounded,
        "stop_reason": executor.stop(),
        "wall_deadline_hit": executor.wall_hit,
        "accounting_ok": accounting_ok,
        "seed": {
            "commits": fixture.initial_batches,
            "logical_bytes": fixture.initial_bytes,
            "wall_ns": seed_wall_ns,
            "commit_latency": seed_latency.json(),
            "note": "seeding is outside the measurement window",
        },
        "window": {
            "wall_ns": window_wall_ns,
            "harness_ns": executor.harness_ns(),
            "model_clock": "virtual arrival clock advanced by actual service durations",
            "paced_cycles": options.paced_cycles,
            "burst_cycles": options.burst_cycles,
            "planned_ops": options.planned_ops(),
            "paced_interval_us": options.paced_interval_us,
            "burst_interval_us": options.burst_interval_us,
        },
        "offered_plan": {
            "seed": options.seed,
            "initial_mib": options.initial_mib,
            "initial_batches": options.initial_batches,
            "entities": options.entities,
            "write_bytes": options.write_bytes,
            "note": "identical fixture and arrival plan for all four cells in a repeat",
        },
        "goals": goals.value,
        "committed": {
            "writes": committed_writes,
            "write_payload_bytes": committed_bytes,
            "head_after_load": info_after.head,
            "events_after_load": info_after.events,
        },
        "counters": executor.counters_json(),
        "latency": executor.stats_json(),
        "read_verification": executor.audit_json(),
        "maintenance_progress": executor.maintenance_json(),
        "bytes": {
            "logical_payload_bytes": final_info.logical_payload_bytes,
            "stored_frame_bytes": final_info.stored_frame_bytes,
            "file_len_bytes": file["file_len_bytes"],
            "file_allocated_bytes": file["file_allocated_bytes"],
            "device_bytes": Value::Null,
            "cgroup_io_bytes": Value::Null,
            "missing": "device-level and cgroup I/O counters are not measured by this study",
            "note": "logical payload is not allocated or device bytes; stored frames are engine bytes; file length and st_blocks are filesystem views. No space-amplification claim is made.",
        },
        "store": {
            "store_id": store_id.to_string(),
            "recovery_mode": final_info.recovery_mode,
            "head_before_oracle": info_after.head,
            "events_before_oracle": info_after.events,
            "head_after_oracle_retry": final_info.head,
        },
        "oracle": oracle.value,
        "evidence": match evidence_report {
            Some(report) => json!({
                "enabled": true,
                "path": report.path,
                "lines": report.lines,
                "bytes": report.bytes,
                "capped": report.capped,
                "dropped": report.dropped,
                "error": report.error,
            }),
            None => json!({"enabled": false, "reason": "--no-evidence"}),
        },
        "limits": budget,
        "throughput_ops_per_service_second": throughput,
        "p99_paced_completion_ns": p99_completion_ns,
        "refused_overflow_total": refusals,
        "root": root.display().to_string(),
    });
    Ok(CellRun {
        value,
        eligible,
        correctness_ok,
        goals_met: goals.met,
        bounded,
        throughput,
        p99_completion_ns,
        refusals,
    })
}

struct Goals {
    met: bool,
    value: Value,
}

impl Goals {
    fn new(options: &Options, spec: &CellSpec, executor: &Executor) -> Self {
        let counts = executor.counters();
        let paced = counts[0];
        let cycles = options.paced_cycles;
        let writes = paced[SLOT_WRITE].completed >= cycles;
        let pins = paced[SLOT_PIN].completed >= cycles;
        let reads = [SLOT_LATEST, SLOT_TEMPORAL, SLOT_RANGE, SLOT_FEED]
            .iter()
            .all(|slot| paced[*slot].completed >= cycles);
        let maintenance = !spec.maintenance
            || (executor.maintenance().ticks >= cycles && executor.maintenance().errors == 0);
        let met = writes && pins && reads && maintenance;
        Self {
            met,
            value: json!({
                "paced_writes_completed": {"goal": cycles, "observed": paced[SLOT_WRITE].completed, "ok": writes},
                "paced_pins_completed": {"goal": cycles, "observed": paced[SLOT_PIN].completed, "ok": pins},
                "paced_latest_points_completed": {"goal": cycles, "observed": paced[SLOT_LATEST].completed},
                "paced_temporal_points_completed": {"goal": cycles, "observed": paced[SLOT_TEMPORAL].completed},
                "paced_range_pages_completed": {"goal": cycles, "observed": paced[SLOT_RANGE].completed},
                "paced_feed_catchups_completed": {"goal": cycles, "observed": paced[SLOT_FEED].completed, "ok": reads},
                "maintenance_ticks": {
                    "goal": if spec.maintenance { cycles } else { 0 },
                    "observed": executor.maintenance().ticks,
                    "ok": maintenance,
                },
                "met": met,
            }),
        }
    }
}

fn throughput(
    executor: &Executor,
    counts: &[[super::exec::ClassCounts; CLASS_COUNT]; 2],
) -> Option<f64> {
    let mut service_ns = 0u128;
    let mut completed = 0u64;
    for (segment, segment_counts) in counts.iter().enumerate() {
        for (slot, slot_counts) in segment_counts.iter().enumerate() {
            service_ns += executor.stats()[segment][slot].service.total();
            completed = completed.saturating_add(slot_counts.completed);
        }
        service_ns += executor.maintenance().service[segment].service.total();
    }
    if service_ns == 0 {
        None
    } else {
        Some(completed as f64 / (service_ns as f64 / 1_000_000_000.0))
    }
}

fn file_stats(root: &Path) -> Result<Value> {
    let path = root.join(super::workspace::AUTHORITY_FILE);
    let meta =
        fs::symlink_metadata(&path).map_err(|error| format!("stat {}: {error}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    Ok(json!({
        "file_len_bytes": meta.len(),
        "file_allocated_bytes": meta.blocks().saturating_mul(512),
        "file_blocks": meta.blocks(),
        "note": "st_blocks * 512 is a filesystem allocation view, not device bytes",
    }))
}
