//! Exact expected-versus-observed comparisons for foreground reads.

use qoredb::{Cut, Page, Version};
use serde_json::{Value, json};

use super::RANGE_ROWS;
use crate::audit_study::fixture::Fixture;

pub fn version(
    entity: &str,
    cut: Cut,
    observed: Option<Version>,
    sequence: u64,
    expected_payload: &str,
    fixture: &Fixture,
) -> Option<Value> {
    let Some(version) = observed else {
        return Some(json!({
            "entity": entity,
            "expected_sequence": sequence,
            "observed": "missing",
        }));
    };
    let payload = version.operation.payload().unwrap_or_default();
    if version.entity != entity
        || version.id.transaction != sequence
        || version.id.ordinal != 0
        || version.event_time != Some(fixture.event_time(sequence))
        || payload != expected_payload
    {
        return Some(json!({
            "entity": entity,
            "cut": cut.sequence,
            "expected_sequence": sequence,
            "observed_sequence": version.id.transaction,
            "expected_event_time": fixture.event_time(sequence),
            "observed_event_time": version.event_time,
            "payload_bytes": payload.len(),
            "expected_payload_bytes": expected_payload.len(),
            "payload_matches": payload == expected_payload,
        }));
    }
    None
}

pub fn range(
    page: &Page<Version, String>,
    expected: &[(String, u64, String)],
    cut: Cut,
) -> Option<Value> {
    let rows = expected.len().min(RANGE_ROWS);
    let expected_next = if expected.len() > RANGE_ROWS {
        Some(expected[RANGE_ROWS - 1].0.clone())
    } else {
        None
    };
    if page.cut != cut {
        return Some(json!({"reason": "page cut differs", "cut": cut.sequence}));
    }
    if page.items.len() != rows {
        return Some(json!({
            "reason": "row count",
            "rows": page.items.len(),
            "expected_rows": rows,
        }));
    }
    if page.next != expected_next {
        return Some(json!({
            "reason": "resume key",
            "next": page.next,
            "expected_next": expected_next,
        }));
    }
    for (index, (version, (entity, sequence, expected_payload))) in
        page.items.iter().zip(expected).enumerate()
    {
        let payload = version.operation.payload().unwrap_or_default();
        if version.entity != *entity
            || version.id.transaction != *sequence
            || version.id.ordinal != 0
            || payload != *expected_payload
        {
            return Some(json!({
                "reason": "row identity or content",
                "row": index,
                "entity": version.entity,
                "expected_entity": entity,
                "sequence": version.id.transaction,
                "expected_sequence": sequence,
                "payload_bytes": payload.len(),
                "expected_payload_bytes": expected_payload.len(),
            }));
        }
    }
    None
}
