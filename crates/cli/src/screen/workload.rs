//! Deterministic synthetic workload: real durable commits plus periodic reopen.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use qoredb::{CommitRequest, Mutation, Operation, Store, StoreOptions};

use crate::{Result, fail};

const EPOCH_BASE: i64 = 1_700_000_000;

pub struct Tracked {
    pub first_payload: String,
    pub latest_payload: String,
    pub latest_time: i64,
    pub versions: u64,
}

pub struct ExecuteOptions {
    pub entities: usize,
    pub max_events: u64,
    pub max_logical_bytes: u64,
    pub reopen_every: u64,
    pub cache_bytes: Option<usize>,
}

pub struct Outcome {
    pub tracked: BTreeMap<String, Tracked>,
    pub payload_sizes: Vec<u64>,
    pub transaction_events: BTreeMap<u64, u64>,
    pub committed: u64,
    pub events: u64,
    pub late_transactions: u64,
    pub late_events: u64,
    pub late_entities: Vec<String>,
    pub logical_bytes: u64,
    pub last_sequence: u64,
    pub receipt_events: u64,
    pub mismatched_receipts: u64,
    pub reopens: u64,
    pub reopen_failures: u64,
    pub reopen_detail: Option<String>,
    pub write_elapsed: Duration,
    pub late_elapsed: Duration,
}

fn store_options(options: &ExecuteOptions) -> StoreOptions {
    let mut store_options = StoreOptions::default();
    if let Some(bytes) = options.cache_bytes {
        store_options.cache_bytes = bytes;
    }
    store_options
}

fn entity_name(index: usize) -> String {
    format!("entity/{index:05}")
}

/// Build a payload of exactly `target` bytes (at least the fixed prefix).
fn payload_for(entity: &str, ordinal: u64, target: usize) -> String {
    let prefix = format!("{{\"entity\":\"{entity}\",\"ordinal\":{ordinal},\"pad\":\"");
    let suffix = "\"}";
    let minimum = prefix.len() + suffix.len() + 1;
    let target = target.max(minimum);
    let mut payload = String::with_capacity(target);
    payload.push_str(&prefix);
    payload.push_str(&"x".repeat(target - prefix.len() - suffix.len()));
    payload.push_str(suffix);
    payload
}

fn track(tracked: &mut BTreeMap<String, Tracked>, entity: &str, payload: &str, event_time: i64) {
    let entry = tracked
        .entry(entity.to_string())
        .or_insert_with(|| Tracked {
            first_payload: payload.to_string(),
            latest_payload: payload.to_string(),
            latest_time: event_time,
            versions: 0,
        });
    entry.latest_payload = payload.to_string();
    entry.latest_time = event_time;
    entry.versions += 1;
}

fn reopen(
    store: Store,
    root: &Path,
    options: &ExecuteOptions,
    outcome: &mut Outcome,
) -> Result<Store> {
    let info = store.info().map_err(fail)?;
    let head_before = info.head;
    let events_before = outcome.events;
    drop(store);
    outcome.reopens += 1;
    let store = Store::open(root, store_options(options)).map_err(fail)?;
    let reopened = store.info().map_err(fail)?;
    if reopened.head != head_before || reopened.events != events_before {
        outcome.reopen_failures += 1;
        outcome.reopen_detail = Some(format!(
            "expected head {head_before} events {events_before}; got head {} events {}",
            reopened.head, reopened.events
        ));
    }
    Ok(store)
}

pub fn execute(
    mut store: Store,
    root: &Path,
    options: &ExecuteOptions,
    progress: &mut dyn Write,
) -> Result<(Store, Outcome)> {
    let mut outcome = Outcome {
        tracked: BTreeMap::new(),
        payload_sizes: Vec::new(),
        transaction_events: BTreeMap::new(),
        committed: 0,
        events: 0,
        late_transactions: 0,
        late_events: 0,
        late_entities: Vec::new(),
        logical_bytes: 0,
        last_sequence: 0,
        receipt_events: 0,
        mismatched_receipts: 0,
        reopens: 0,
        reopen_failures: 0,
        reopen_detail: None,
        write_elapsed: Duration::ZERO,
        late_elapsed: Duration::ZERO,
    };

    let started = Instant::now();
    let late_count = (options.entities / 4).max(1);
    let late_count_u64 = late_count as u64;
    let write_event_cap = options.max_events.saturating_sub(late_count_u64).max(1);
    let write_byte_cap = options
        .max_logical_bytes
        .saturating_sub(late_count_u64.saturating_mul(96))
        .max(64);
    while outcome.events < write_event_cap && outcome.logical_bytes < write_byte_cap {
        let desired = (1 + (outcome.committed as usize % 3)).min(options.entities);
        let mut mutations = Vec::new();
        let mut planned_bytes = 0u64;
        for (planned_events, slot) in (0..desired).enumerate() {
            if outcome.events + planned_events as u64 >= write_event_cap {
                break;
            }
            let remaining = write_byte_cap.saturating_sub(outcome.logical_bytes + planned_bytes);
            if remaining < 64 {
                break;
            }
            let index = (outcome.committed as usize + slot) % options.entities;
            let entity = entity_name(index);
            let target = (96 + (index * 37 + outcome.committed as usize * 11 + slot * 17) % 240)
                .min(remaining as usize);
            let ordinal = outcome.events + planned_events as u64;
            let payload = payload_for(&entity, ordinal, target);
            if payload.len() as u64 > remaining {
                break;
            }
            planned_bytes += payload.len() as u64;
            mutations.push(Mutation {
                entity,
                event_time: Some(EPOCH_BASE + (outcome.committed * 10 + slot as u64) as i64),
                operation: Operation::Put { payload },
            });
        }
        if mutations.is_empty() {
            break;
        }
        let request = CommitRequest {
            request_id: format!("screen/{:08}", outcome.committed + 1),
            mutations,
        };
        let receipt = store.commit(&request).map_err(fail)?;
        outcome.committed += 1;
        outcome.events += u64::from(receipt.events);
        outcome.receipt_events += u64::from(receipt.events);
        outcome.last_sequence = receipt.sequence;
        if usize::from(receipt.events) != request.mutations.len() {
            outcome.mismatched_receipts += 1;
        }
        *outcome
            .transaction_events
            .entry(u64::from(receipt.events))
            .or_default() += 1;
        for mutation in &request.mutations {
            let Operation::Put { payload } = &mutation.operation else {
                continue;
            };
            outcome.logical_bytes += payload.len() as u64;
            outcome.payload_sizes.push(payload.len() as u64);
            track(
                &mut outcome.tracked,
                &mutation.entity,
                payload,
                mutation.event_time.unwrap_or(0),
            );
        }
        if options.reopen_every > 0 && outcome.committed.is_multiple_of(options.reopen_every) {
            store = reopen(store, root, options, &mut outcome)?;
        }
    }
    outcome.write_elapsed = started.elapsed();

    let late_started = Instant::now();
    if outcome.events < options.max_events && outcome.logical_bytes < options.max_logical_bytes {
        for position in 0..late_count {
            if outcome.events >= options.max_events {
                break;
            }
            let remaining = options
                .max_logical_bytes
                .saturating_sub(outcome.logical_bytes);
            if remaining < 64 {
                break;
            }
            let index = (position * 5 + 1) % options.entities;
            let entity = entity_name(index);
            let target = 96usize.min(remaining as usize);
            let payload = payload_for(&entity, outcome.events + 100_000, target);
            if payload.len() as u64 > remaining {
                break;
            }
            let event_time = EPOCH_BASE - 86_400 - position as i64 * 1_000;
            let request = CommitRequest {
                request_id: format!("screen/late/{:04}", position + 1),
                mutations: vec![Mutation {
                    entity: entity.clone(),
                    event_time: Some(event_time),
                    operation: Operation::Put {
                        payload: payload.clone(),
                    },
                }],
            };
            let receipt = store.commit(&request).map_err(fail)?;
            outcome.events += u64::from(receipt.events);
            outcome.logical_bytes += payload.len() as u64;
            outcome.payload_sizes.push(payload.len() as u64);
            outcome.last_sequence = receipt.sequence;
            outcome.late_transactions += 1;
            outcome.late_events += u64::from(receipt.events);
            *outcome
                .transaction_events
                .entry(u64::from(receipt.events))
                .or_default() += 1;
            track(&mut outcome.tracked, &entity, &payload, event_time);
            outcome.late_entities.push(entity);
        }
        store = reopen(store, root, options, &mut outcome)?;
        let _ = writeln!(
            progress,
            "{}",
            serde_json::json!({
                "phase": "late",
                "late_transactions": outcome.late_transactions,
            })
        );
    }
    outcome.late_elapsed = late_started.elapsed();

    Ok((store, outcome))
}
