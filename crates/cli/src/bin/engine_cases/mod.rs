//! QoreDB semantic fixtures executed against the current engine API.

use qoredb::{CommitRequest, PageLimits, Selector, Store, StoreOptions, Version};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScenario {
    kind: String,
    requests: Vec<CommitRequest>,
    probe: Probe,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    LatestPayload { entity: String },
    EventTimePayload { entity: String, at: i64 },
    OldestPayload { entity: String },
    HistoryCount { entity: String },
    HistoryOps { entity: String },
    DeletedContent { entity: String },
    RetryKeepsHead {},
    ReopenLatest { entity: String },
    RangeEntities {},
    FeedTransactions {},
}

pub fn answer(scenario: Value) -> Result<(String, String), String> {
    let raw: RawScenario =
        serde_json::from_value(scenario).map_err(|error| format!("scenario: {error}"))?;
    if raw.kind != "event_log" {
        return Err(format!(
            "qoredb scenario kind must be event_log, got {}",
            raw.kind
        ));
    }
    if raw.requests.is_empty() {
        return Err("event log has no requests".into());
    }
    let dir = tempfile::tempdir().map_err(|error| format!("tempdir: {error}"))?;
    let store_path = dir.path().join("store");
    let mut store = Store::create(&store_path, StoreOptions::default())
        .map_err(|error| format!("create store: {error}"))?;
    for request in &raw.requests {
        store
            .commit(request)
            .map_err(|error| format!("commit {}: {error}", request.request_id))?;
    }
    let cut = store.pin(None).map_err(|error| format!("pin: {error}"))?;
    let limits = PageLimits::default();
    let (probe, answer) = match raw.probe {
        Probe::LatestPayload { entity } => {
            let version = store
                .point(cut, &entity, Selector::Latest)
                .map_err(|error| format!("latest point: {error}"))?;
            ("latest_payload", payload_token(version.as_ref()))
        }
        Probe::EventTimePayload { entity, at } => {
            let version = store
                .point(cut, &entity, Selector::EventTime(at))
                .map_err(|error| format!("event-time point: {error}"))?;
            ("event_time_payload", payload_token(version.as_ref()))
        }
        Probe::OldestPayload { entity } => {
            let version = store
                .point(cut, &entity, Selector::Oldest)
                .map_err(|error| format!("oldest point: {error}"))?;
            ("oldest_payload", payload_token(version.as_ref()))
        }
        Probe::HistoryCount { entity } => {
            let mut after = 0;
            let mut count = 0u64;
            loop {
                let page = store
                    .history(cut, &entity, after, limits)
                    .map_err(|error| format!("history: {error}"))?;
                count += page.items.len() as u64;
                match page.next {
                    Some(next) => after = next,
                    None => break,
                }
            }
            ("history_count", count.to_string())
        }
        Probe::HistoryOps { entity } => {
            let mut after = 0;
            let mut ops = Vec::new();
            loop {
                let page = store
                    .history(cut, &entity, after, limits)
                    .map_err(|error| format!("history: {error}"))?;
                ops.extend(page.items.iter().map(operation_token));
                match page.next {
                    Some(next) => after = next,
                    None => break,
                }
            }
            (
                "history_ops",
                if ops.is_empty() {
                    "none".into()
                } else {
                    ops.join(",")
                },
            )
        }
        Probe::DeletedContent { entity } => {
            let view = store
                .deleted_content(cut, &entity)
                .map_err(|error| format!("deleted content: {error}"))?;
            let token = match view {
                None => "no_content".to_string(),
                Some((_marker, Some(content))) => payload_token(Some(&content)),
                Some((_marker, None)) => "retained_none".to_string(),
            };
            ("deleted_content", token)
        }
        Probe::RetryKeepsHead {} => {
            let head = store
                .info()
                .map_err(|error| format!("info before retry: {error}"))?
                .head;
            let last = raw
                .requests
                .last()
                .ok_or("retry probe needs at least one request")?;
            let receipt = store
                .commit(last)
                .map_err(|error| format!("retry commit: {error}"))?;
            let after = store
                .info()
                .map_err(|error| format!("info after retry: {error}"))?
                .head;
            let unchanged = after == head && receipt.sequence == head;
            (
                "retry_keeps_head",
                if unchanged { "unchanged" } else { "changed" }.to_string(),
            )
        }
        Probe::ReopenLatest { entity } => {
            let before = payload_token(
                store
                    .point(cut, &entity, Selector::Latest)
                    .map_err(|error| format!("latest before reopen: {error}"))?
                    .as_ref(),
            );
            drop(store);
            let reopened = Store::open(&store_path, StoreOptions::default())
                .map_err(|error| format!("reopen: {error}"))?;
            let reopened_cut = reopened
                .pin(None)
                .map_err(|error| format!("pin after reopen: {error}"))?;
            let after = payload_token(
                reopened
                    .point(reopened_cut, &entity, Selector::Latest)
                    .map_err(|error| format!("latest after reopen: {error}"))?
                    .as_ref(),
            );
            (
                "reopen_latest_payload",
                if before == after {
                    after
                } else {
                    "mismatch".to_string()
                },
            )
        }
        Probe::RangeEntities {} => {
            let mut after: Option<String> = None;
            let mut entities = Vec::new();
            loop {
                let page = store
                    .range(cut, after.as_deref(), limits)
                    .map_err(|error| format!("range: {error}"))?;
                entities.extend(page.items.iter().map(|version| version.entity.clone()));
                match page.next {
                    Some(next) => after = Some(next),
                    None => break,
                }
            }
            entities.sort();
            (
                "range_entities",
                if entities.is_empty() {
                    "none".into()
                } else {
                    entities.join(",")
                },
            )
        }
        Probe::FeedTransactions {} => {
            let mut after = 0;
            let mut count = 0u64;
            loop {
                let page = store
                    .feed(cut, after, limits)
                    .map_err(|error| format!("feed: {error}"))?;
                count += page.items.len() as u64;
                match page.next {
                    Some(next) => after = next,
                    None => break,
                }
            }
            ("feed_transactions", count.to_string())
        }
    };
    Ok((probe.to_string(), answer))
}

fn payload_token(version: Option<&Version>) -> String {
    match version {
        None => "absent".to_string(),
        Some(version) if version.operation.is_deleted() => "deleted".to_string(),
        Some(version) => match version.operation.payload() {
            Some("") => "empty".to_string(),
            Some(payload) => payload.to_string(),
            None => "deleted".to_string(),
        },
    }
}

fn operation_token(version: &Version) -> &'static str {
    match &version.operation {
        qoredb::Operation::Put { .. } => "put",
        qoredb::Operation::Delete { .. } => "delete",
        qoredb::Operation::Restore { .. } => "restore",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event_scenario(probe: serde_json::Value) -> serde_json::Value {
        json!({
            "kind": "event_log",
            "requests": [
                {"request_id": "r1", "mutations": [{"entity": "msg/a", "event_time": 10, "operation": {"kind": "put", "payload": "red"}}]},
                {"request_id": "r2", "mutations": [{"entity": "msg/a", "event_time": 20, "operation": {"kind": "put", "payload": "blue"}}]},
                {"request_id": "r3", "mutations": [{"entity": "msg/a", "event_time": 30, "operation": {"kind": "delete", "reason": "policy"}}]}
            ],
            "probe": probe
        })
    }

    #[test]
    fn latest_delete_and_deleted_content_are_exact() {
        let (probe, value) = super::answer(event_scenario(
            json!({"kind": "latest_payload", "entity": "msg/a"}),
        ))
        .expect("latest");
        assert_eq!(probe, "latest_payload");
        assert_eq!(value, "deleted");
        let (probe, value) = super::answer(event_scenario(
            json!({"kind": "deleted_content", "entity": "msg/a"}),
        ))
        .expect("content");
        assert_eq!(probe, "deleted_content");
        assert_eq!(value, "blue");
        let (probe, value) = super::answer(event_scenario(
            json!({"kind": "history_ops", "entity": "msg/a"}),
        ))
        .expect("history");
        assert_eq!(probe, "history_ops");
        assert_eq!(value, "put,put,delete");
    }

    #[test]
    fn retry_keeps_head_and_feed_counts_transactions() {
        let (probe, value) =
            super::answer(event_scenario(json!({"kind": "retry_keeps_head"}))).expect("retry");
        assert_eq!(probe, "retry_keeps_head");
        assert_eq!(value, "unchanged");
        let (probe, value) =
            super::answer(event_scenario(json!({"kind": "feed_transactions"}))).expect("feed");
        assert_eq!(probe, "feed_transactions");
        assert_eq!(value, "3");
    }

    #[test]
    fn reopen_latest_preserves_payload() {
        let scenario = json!({
            "kind": "event_log",
            "requests": [
                {"request_id": "r1", "mutations": [{"entity": "msg/i", "event_time": 10, "operation": {"kind": "put", "payload": "persisted"}}]}
            ],
            "probe": {"kind": "reopen_latest", "entity": "msg/i"}
        });
        let (probe, value) = super::answer(scenario).expect("reopen");
        assert_eq!(probe, "reopen_latest_payload");
        assert_eq!(value, "persisted");
    }

    #[test]
    fn unsupported_probe_is_rejected() {
        assert!(answer(event_scenario(json!({"kind": "not_a_probe"}))).is_err());
        assert!(answer(json!({"kind": "other", "requests": [], "probe": {"kind": "latest_payload", "entity": "a"}})).is_err());
    }
}
