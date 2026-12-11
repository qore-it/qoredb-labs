//! Reduced, disposable synthetic workload screen.
//!
//! Real durable commits, real reopens, real paged reads, and a report that
//! separates logical payload bytes from physical frame bytes. It makes no
//! capacity claim and removes only paths it created in this run.

mod cleanup;
mod reads;
mod report;
mod workload;

use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use qoredb::{RecoveryMode, Selector, Store};
use serde_json::{Value, json};

use crate::args::Args;
use crate::commands::recovery_mode;
use crate::output;
use crate::{Failure, Result, fail};
use report::Tally;

const HARD_MAX_ENTITIES: usize = 10_000;
const HARD_MAX_EVENTS: u64 = 300_000;
const HARD_MAX_LOGICAL_BYTES: u64 = 128 * 1024 * 1024;

struct Options {
    entities: usize,
    events_per_entity: usize,
    max_events: u64,
    max_logical_bytes: u64,
    page_rows: usize,
    reopen_every: u64,
    cleanup: bool,
    cache_bytes: Option<usize>,
    recovery_mode: Option<RecoveryMode>,
}

fn parse_options(args: &Args) -> Result<Options> {
    args.reject_unknown(&[
        "entities",
        "events-per-entity",
        "max-events",
        "max-logical-bytes",
        "page-rows",
        "reopen-every",
        "cache-bytes",
        "recovery-mode",
        "cleanup",
        "pretty",
    ])?;
    args.reject_extra_positionals(1)?;
    let entities = args.optional_usize("entities")?.unwrap_or(48);
    let events_per_entity = args.optional_usize("events-per-entity")?.unwrap_or(10);
    let max_events = args
        .optional_u64("max-events")?
        .unwrap_or_else(|| (entities as u64).saturating_mul(events_per_entity as u64));
    let max_logical_bytes = args.optional_u64("max-logical-bytes")?.unwrap_or(1_500_000);
    let page_rows = args.optional_usize("page-rows")?.unwrap_or(16);
    let reopen_every = args.optional_u64("reopen-every")?.unwrap_or(8);
    for (label, value, max) in [
        ("entities", entities as u64, HARD_MAX_ENTITIES as u64),
        (
            "events-per-entity",
            events_per_entity as u64,
            HARD_MAX_EVENTS,
        ),
        ("max-events", max_events, HARD_MAX_EVENTS),
        (
            "max-logical-bytes",
            max_logical_bytes,
            HARD_MAX_LOGICAL_BYTES,
        ),
    ] {
        if value == 0 {
            return Err(Failure::usage(format!("--{label} must be at least 1")));
        }
        if value > max {
            return Err(Failure::usage(format!(
                "--{label} {value} exceeds the reduced screen cap {max}; this is not a capacity run"
            )));
        }
    }
    if page_rows == 0 || page_rows > 256 {
        return Err(Failure::usage(
            "--page-rows must be between 1 and 256 (engine page limit)",
        ));
    }
    if reopen_every > 1_000_000 {
        return Err(Failure::usage("--reopen-every is too large"));
    }
    Ok(Options {
        entities,
        events_per_entity,
        max_events,
        max_logical_bytes,
        page_rows,
        reopen_every,
        cleanup: args.has("cleanup"),
        cache_bytes: args.optional_usize("cache-bytes")?,
        recovery_mode: recovery_mode(args)?,
    })
}

fn store_options(options: &Options) -> qoredb::StoreOptions {
    let mut store_options = qoredb::StoreOptions::default();
    if let Some(bytes) = options.cache_bytes {
        store_options.cache_bytes = bytes;
    }
    store_options
}

pub fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    let options = parse_options(args)?;
    let root = PathBuf::from(args.arg(0, "ROOT")?);
    if root.exists() {
        return Err(Failure::usage(
            "screen requires a new ROOT that does not exist; existing paths are never removed",
        ));
    }
    let store = match options.recovery_mode {
        Some(mode) => Store::create_with_recovery(&root, store_options(&options), mode),
        None => Store::create(&root, store_options(&options)),
    }
    .map_err(fail)?;
    let owned = cleanup::capture(&root).map_err(fail)?;
    let initial = store.info().map_err(fail)?;
    output::progress(
        err,
        &json!({"phase": "write", "store_id": initial.store_id.to_string()}),
    );

    let execute_options = workload::ExecuteOptions {
        entities: options.entities,
        max_events: options.max_events,
        max_logical_bytes: options.max_logical_bytes,
        reopen_every: options.reopen_every,
        cache_bytes: options.cache_bytes,
    };
    let (store, outcome) = workload::execute(store, &root, &execute_options, err)?;

    output::progress(err, &json!({"phase": "read"}));
    let mut checks: Vec<Value> = Vec::new();
    let info = store.info().map_err(fail)?;
    let mut info_tally = Tally::new("store_info");
    info_tally.record(
        info.events == outcome.events,
        format!(
            "info.events {} != committed events {}",
            info.events, outcome.events
        ),
    );
    info_tally.record(
        info.head == outcome.last_sequence,
        format!(
            "info.head {} != last sequence {}",
            info.head, outcome.last_sequence
        ),
    );
    info_tally.record(
        info.logical_payload_bytes == outcome.logical_bytes,
        format!(
            "info.logical_payload_bytes {} != payload written {}",
            info.logical_payload_bytes, outcome.logical_bytes
        ),
    );
    info_tally.finish(&mut checks);

    let mut contract_tally = Tally::new("receipt_contract");
    contract_tally.record(
        outcome.mismatched_receipts == 0,
        format!(
            "{} receipt(s) reported a different event count",
            outcome.mismatched_receipts
        ),
    );
    contract_tally.record(
        outcome.receipt_events + outcome.late_events == outcome.events,
        format!(
            "receipt event sum {} + late events {} != observed events {}",
            outcome.receipt_events, outcome.late_events, outcome.events
        ),
    );
    contract_tally.finish(&mut checks);
    let mut reopen_tally = Tally::new("reopen");
    reopen_tally.record(
        outcome.reopen_failures == 0,
        outcome
            .reopen_detail
            .clone()
            .unwrap_or_else(|| "no failure".into()),
    );
    reopen_tally.finish(&mut checks);

    let read_started = Instant::now();
    let sample = reads::sample_entities(&outcome.tracked, &outcome.late_entities);
    let read = reads::verify(
        &store,
        &outcome.tracked,
        &sample,
        options.page_rows,
        &mut checks,
    )?;
    let mut feed_tally = Tally::new("feed_totals");
    feed_tally.record(
        read.feed_transactions == outcome.committed + outcome.late_transactions,
        format!(
            "{} feed transaction(s); expected {}",
            read.feed_transactions,
            outcome.committed + outcome.late_transactions
        ),
    );
    feed_tally.record(
        read.feed_events == outcome.events,
        format!(
            "{} feed event(s) != {} committed",
            read.feed_events, outcome.events
        ),
    );
    feed_tally.finish(&mut checks);
    let read_elapsed = read_started.elapsed();

    let final_info = store.info().map_err(fail)?;
    drop(store);
    let final_reopen_ok = match Store::open(&root, store_options(&options)) {
        Ok(reopened) => match reopened.info() {
            Ok(reopened_info) => {
                let mut ok = reopened_info.events == final_info.events
                    && reopened_info.head == final_info.head;
                if ok && let Some(entity) = sample.first() {
                    ok = match reads::point(&reopened, entity, Selector::Latest) {
                        Ok(Some(version)) => outcome.tracked.get(entity).is_some_and(|entry| {
                            reads::payload_of(&version) == Some(entry.latest_payload.as_str())
                        }),
                        _ => false,
                    };
                }
                ok
            }
            Err(_) => false,
        },
        Err(_) => false,
    };
    checks.push(json!({
        "name": "final_reopen",
        "ok": final_reopen_ok,
        "detail": format!(
            "expected events {} and head {}",
            final_info.events, final_info.head
        ),
    }));

    let failed_names: Vec<String> = checks
        .iter()
        .filter(|check| check["ok"] != Value::Bool(true))
        .filter_map(|check| check["name"].as_str().map(str::to_string))
        .collect();
    let ok = failed_names.is_empty();
    let logical = final_info.logical_payload_bytes;
    let frame = final_info.stored_frame_bytes;
    let frame_ratio = if logical == 0 {
        Value::Null
    } else {
        json!(frame as f64 / logical as f64)
    };
    let ingest_elapsed = outcome.write_elapsed + outcome.late_elapsed;
    let mut report = json!({
        "screen": "reduced-synthetic",
        "claim": "none",
        "baseline": "not qualified; this reduced synthetic workload makes no capacity claim",
        "root": root.display().to_string(),
        "store_id": final_info.store_id.to_string(),
        "recovery_mode": output::to_value(&final_info.recovery_mode)?,
        "caps": {
            "entities": options.entities,
            "events_per_entity": options.events_per_entity,
            "max_events": options.max_events,
            "max_logical_bytes": options.max_logical_bytes,
            "page_rows": options.page_rows,
            "reopen_every": options.reopen_every,
        },
        "workload": {
            "transactions": outcome.committed,
            "events": outcome.events,
            "late_transactions": outcome.late_transactions,
            "cli_logical_payload_bytes": outcome.logical_bytes,
        },
        "store": output::to_value(&final_info)?,
        "logical_vs_physical": {
            "logical_payload_bytes": logical,
            "stored_frame_bytes": frame,
            "frame_bytes_per_logical_byte": frame_ratio,
            "device_bytes": Value::Null,
            "note": "logical payload bytes are not allocated or device bytes; stored_frame_bytes is the engine-reported physical frame size. No space-amplification claim is made.",
        },
        "distribution": {
            "payload_bytes": output::percentile_us(&outcome.payload_sizes),
            "events_per_transaction": outcome.transaction_events
                .iter()
                .map(|(events, count)| (events.to_string(), json!(count)))
                .collect::<serde_json::Map<String, Value>>(),
            "versions_per_entity": output::percentile_us(
                &outcome.tracked.values().map(|entry| entry.versions).collect::<Vec<_>>()
            ),
            "entity_count": outcome.tracked.len(),
        },
        "performance": {
            "write_ms": outcome.write_elapsed.as_millis() as u64,
            "late_ms": outcome.late_elapsed.as_millis() as u64,
            "read_ms": read_elapsed.as_millis() as u64,
            "ingest_ms": ingest_elapsed.as_millis() as u64,
            "commits_per_second": output::rate(
                outcome.committed + outcome.late_transactions,
                ingest_elapsed,
            ),
            "events_per_second": output::rate(outcome.events, ingest_elapsed),
            "point_latency_us": output::percentile_us(&read.latencies),
        },
        "durability": {
            "reopens": outcome.reopens,
            "reopen_failures": outcome.reopen_failures,
            "final_reopen_ok": final_reopen_ok,
        },
        "reads": {
            "point_samples": read.sample_len,
            "history_pages": read.history_pages,
            "feed_pages": read.feed_pages,
            "range_pages": read.range_pages,
        },
        "checks": checks,
        "ok": ok,
    });
    report["cleanup"] = if options.cleanup {
        match cleanup::cleanup(&owned) {
            Ok(cleanup) => json!({
                "performed": true,
                "removed_authority": cleanup.removed_authority,
                "root_removed": cleanup.root_removed,
                "preserved_entries": cleanup.preserved_entries,
                "refused": cleanup.refused,
            }),
            Err(error) => json!({"performed": false, "error": error.to_string()}),
        }
    } else {
        json!({"performed": false, "reason": "store retained; pass --cleanup to remove only the authority created by this run"})
    };
    if args.has("pretty") {
        output::emit_pretty(out, &report)?;
    } else {
        output::emit(out, &report)?;
    }

    if !ok {
        return Err(Failure::new(format!(
            "screen checks failed: {}",
            failed_names.join(", ")
        )));
    }
    Ok(())
}
