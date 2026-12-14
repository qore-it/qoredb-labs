//! Small parsing and scratch-input helpers for the check-store runner.

use std::fs;
use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

use super::super::model::{self, Model, RecordedTransaction};
use super::super::plan::{self, CommitSpec, Op, Plan};

pub(super) struct IngestSummary {
    pub committed: u64,
    pub replayed: u64,
    pub failed: u64,
    pub head_after: u64,
    pub events_after: Option<u64>,
    pub logical_payload_bytes: Option<u64>,
    pub stored_frame_bytes: Option<u64>,
    pub consistent: bool,
    pub complete: bool,
}

pub(super) struct StoreInfo {
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
}

pub(super) struct FeedPage {
    pub items: Vec<Value>,
    pub next: Option<u64>,
}

pub(crate) struct IndexStatus {
    pub(crate) through: u64,
    pub(crate) head: u64,
    pub(crate) complete: bool,
}

pub(super) fn write_commits(
    path: &Path,
    plan: &Plan,
    commits: &[CommitSpec],
) -> Result<(), GoalError> {
    let documents = plan::document_map(plan)?;
    let mut text = String::new();
    for commit in commits {
        let mut mutations = Vec::with_capacity(commit.mutations.len());
        for mutation in &commit.mutations {
            let body = mutation
                .text
                .as_deref()
                .or_else(|| documents.get(mutation.entity.as_str()).copied())
                .unwrap_or("");
            let operation = match mutation.op {
                Op::Put => json!({"kind": "put", "payload": body}),
                Op::Delete => json!({
                    "kind": "delete",
                    "reason": mutation.reason.as_deref().unwrap_or("deleted"),
                }),
                Op::Restore => json!({"kind": "restore", "payload": body}),
            };
            mutations.push(json!({
                "entity": mutation.entity,
                "event_time": mutation.event_time,
                "operation": operation,
            }));
        }
        let request = json!({"request_id": commit.request, "mutations": mutations});
        text.push_str(&serde_json::to_string(&request)?);
        text.push('\n');
    }
    fs::write(path, text)?;
    Ok(())
}

pub(super) fn ingest_summary(value: &Value) -> Result<IngestSummary, String> {
    let store = value.get("store").filter(|store| !store.is_null());
    let observed = store
        .and_then(|store| store.get("head"))
        .and_then(Value::as_u64);
    Ok(IngestSummary {
        committed: u64_of(value, "committed")?,
        replayed: u64_of(value, "replayed")?,
        failed: u64_of(value, "failed")?,
        head_after: observed.ok_or("ingest summary has no store head")?,
        events_after: store
            .and_then(|store| store.get("events"))
            .and_then(Value::as_u64),
        logical_payload_bytes: store
            .and_then(|store| store.get("logical_payload_bytes"))
            .and_then(Value::as_u64),
        stored_frame_bytes: store
            .and_then(|store| store.get("stored_frame_bytes"))
            .and_then(Value::as_u64),
        consistent: value
            .get("store_consistent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        complete: value
            .get("input_complete")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

pub(super) fn store_info(value: &Value) -> Result<StoreInfo, String> {
    Ok(StoreInfo {
        head: u64_of(value, "head")?,
        events: u64_of(value, "events")?,
        logical_payload_bytes: u64_of(value, "logical_payload_bytes")?,
        stored_frame_bytes: u64_of(value, "stored_frame_bytes")?,
    })
}

pub(super) fn feed_page(value: &Value) -> Result<FeedPage, String> {
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or("feed page has no items")?
        .clone();
    let next = match value.get("next") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => number
            .as_u64()
            .ok_or("feed next is not a non-negative integer")
            .map(Some)?,
        _ => return Err("missing or invalid feed next sequence".into()),
    };
    Ok(FeedPage { items, next })
}

pub(super) fn index_status(value: &Value) -> Result<IndexStatus, String> {
    Ok(IndexStatus {
        through: u64_of(value, "through")?,
        head: u64_of(value, "head")?,
        complete: value
            .get("complete")
            .and_then(Value::as_bool)
            .ok_or("index output has no complete bool")?,
    })
}

pub(super) fn expected_transaction(
    model: &Model,
    transaction: &RecordedTransaction,
    store_id: &[u8; 16],
) -> Value {
    let events: Vec<Value> = transaction
        .events
        .iter()
        .filter_map(|id| {
            model
                .versions
                .iter()
                .find(|version| version.id == *id)
                .map(model::version_json)
        })
        .collect();
    json!({
        "store_id": store_id,
        "sequence": transaction.sequence,
        "request_id": transaction.request_id,
        "events": events,
    })
}

pub(super) fn feed_digest(items: &[Value]) -> Result<String, GoalError> {
    Ok(sha256_hex(&serde_json::to_vec(items)?))
}

pub(super) fn backup_report(value: &Value) -> Result<(Value, u64, String), String> {
    let store = value.get("store").cloned().ok_or("report has no store")?;
    Ok((
        store,
        u64_of(value, "physical_bytes")?,
        value
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or("report has no sha256")?
            .to_string(),
    ))
}

pub(super) fn u64_of(value: &Value, name: &str) -> Result<u64, String> {
    value
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("field {name} is not a non-negative integer"))
}

pub(super) fn path_string(path: &Path) -> Result<String, GoalError> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| GoalError::Invalid(format!("path {} is not UTF-8", path.display())))
}
