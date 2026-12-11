//! Narrow typed projection for the reasoning study.
//!
//! The retrieval oracle executes the scenario; this module only serializes the
//! executed result into the frozen typed answer shape. It never reads a model
//! answer or a reference.

use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypedAnswer {
    Scalar { value: String },
    Integer { value: i64 },
    Sequence { entity: String, ops: Vec<String> },
    IdSet { namespace: String, ids: Vec<String> },
    Status { value: String },
    Spans { resource: String, spans: Vec<Span> },
}

#[derive(Serialize)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

pub fn project(probe: &str, scenario: &Value, answer: &str) -> Result<TypedAnswer, String> {
    let scalar = |value: &str| TypedAnswer::Scalar {
        value: value.to_string(),
    };
    match probe {
        "latest_payload"
        | "event_time_payload"
        | "oldest_payload"
        | "reopen_latest_payload"
        | "deleted_content"
        | "retry_keeps_head" => Ok(scalar(answer)),
        "history_ops" => Ok(TypedAnswer::Sequence {
            entity: probe_field(scenario, "entity")?,
            ops: split_list(answer),
        }),
        "history_count" | "feed_transactions" | "max_concurrent" | "first_fit" => {
            let value = answer
                .parse::<i64>()
                .map_err(|_| format!("probe {probe} did not return an integer: {answer}"))?;
            Ok(TypedAnswer::Integer { value })
        }
        "range_entities" => Ok(TypedAnswer::IdSet {
            namespace: "entity".into(),
            ids: split_list(answer),
        }),
        "active_at" | "conflict_resources" => Ok(TypedAnswer::IdSet {
            namespace: "resource".into(),
            ids: split_list(answer),
        }),
        "boundary_status" => Ok(TypedAnswer::Status {
            value: answer.to_string(),
        }),
        "merged_spans" => Ok(TypedAnswer::Spans {
            resource: probe_field(scenario, "resource")?,
            spans: split_spans(answer)?,
        }),
        other => Err(format!("unsupported probe {other}")),
    }
}

fn probe_field(scenario: &Value, field: &str) -> Result<String, String> {
    scenario
        .get("probe")
        .and_then(|probe| probe.get(field))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("scenario probe has no {field}"))
}

fn split_list(answer: &str) -> Vec<String> {
    if answer == "none" || answer.is_empty() {
        return Vec::new();
    }
    answer.split(',').map(str::to_string).collect()
}

fn split_spans(answer: &str) -> Result<Vec<Span>, String> {
    if answer == "none" || answer.is_empty() {
        return Ok(Vec::new());
    }
    answer
        .split(',')
        .map(|span| {
            let (start, end) = span
                .split_once('-')
                .ok_or_else(|| format!("span {span} is not start-end"))?;
            Ok(Span {
                start: start.parse().map_err(|_| format!("span start {start}"))?,
                end: end.parse().map_err(|_| format!("span end {end}"))?,
            })
        })
        .collect()
}
