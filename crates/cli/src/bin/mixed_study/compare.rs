//! Exact expected-versus-observed comparisons for product responses.

use qoredb::{CommitRequest, Operation, Page, Transaction, Version};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::hex;
use super::model::{ExpectedRange, ExpectedVersion};

pub struct Check {
    pub ok: bool,
    pub detail: Value,
}

pub fn payload_sha(payload: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(payload.as_bytes());
    hex(&digest.finalize())
}

pub fn check_version(
    entity: &str,
    observed: &Option<Version>,
    expected: &Option<ExpectedVersion>,
) -> Check {
    match (expected, observed) {
        (None, None) => Check {
            ok: true,
            detail: json!({"expected_present": false, "observed_present": false}),
        },
        (None, Some(version)) => Check {
            ok: false,
            detail: json!({
                "reason": "unexpected version returned",
                "observed_sequence": version.id.transaction,
                "observed_event_time": version.event_time,
            }),
        },
        (Some(expected), None) => Check {
            ok: false,
            detail: json!({
                "reason": "expected version missing",
                "expected_sequence": expected.sequence,
                "expected_event_time": expected.event_time,
                "expected_payload_sha256": payload_sha(&expected.payload),
            }),
        },
        (Some(expected), Some(version)) => {
            let observed_payload = version.operation.payload().unwrap_or_default();
            let payload_ok = observed_payload == expected.payload;
            let ok = version.entity == entity
                && version.id.transaction == expected.sequence
                && version.id.ordinal == 0
                && version.event_time == Some(expected.event_time)
                && payload_ok;
            Check {
                ok,
                detail: json!({
                    "entity": entity,
                    "expected_sequence": expected.sequence,
                    "observed_sequence": version.id.transaction,
                    "expected_event_time": expected.event_time,
                    "observed_event_time": version.event_time,
                    "expected_payload_bytes": expected.payload.len(),
                    "observed_payload_bytes": observed_payload.len(),
                    "expected_payload_sha256": payload_sha(&expected.payload),
                    "observed_payload_sha256": payload_sha(observed_payload),
                    "payload_matches": payload_ok,
                }),
            }
        }
    }
}

pub fn check_range(observed: &Page<Version, String>, expected: &ExpectedRange) -> Check {
    let mut mismatch = None;
    if observed.items.len() != expected.rows.len() {
        mismatch = Some(format!(
            "row count {} != {}",
            observed.items.len(),
            expected.rows.len()
        ));
    }
    if observed.next != expected.next {
        mismatch = Some(format!(
            "resume key {:?} != {:?}",
            observed.next, expected.next
        ));
    }
    for (index, (row, expected_row)) in observed.items.iter().zip(&expected.rows).enumerate() {
        let observed_payload = row.operation.payload().unwrap_or_default();
        if row.entity != expected_row.entity
            || row.id.transaction != expected_row.version.sequence
            || row.id.ordinal != 0
            || row.event_time != Some(expected_row.version.event_time)
            || observed_payload != expected_row.version.payload
        {
            mismatch = Some(format!("row {index} version or payload mismatch"));
            break;
        }
    }
    Check {
        ok: mismatch.is_none(),
        detail: json!({
            "rows": observed.items.len(),
            "expected_rows": expected.rows.len(),
            "next": observed.next,
            "expected_next": expected.next,
            "mismatch": mismatch,
            "expected_first_sequence": expected.rows.first().map(|row| row.version.sequence),
            "observed_first_sequence": observed.items.first().map(|row| row.id.transaction),
        }),
    }
}

pub fn check_transaction(observed: &Transaction, expected: &CommitRequest) -> Check {
    let mut mutation_match = observed.events.len() == expected.mutations.len();
    let mut events = Vec::with_capacity(observed.events.len());
    if mutation_match {
        for (event, mutation) in observed.events.iter().zip(&expected.mutations) {
            let expected_operation = match &mutation.operation {
                Operation::Put { payload } => Some(payload.as_str()),
                Operation::Restore { payload } => Some(payload.as_str()),
                Operation::Delete { .. } => None,
            };
            let same = event.entity == mutation.entity
                && event.event_time == mutation.event_time
                && match (&event.operation, expected_operation) {
                    (Operation::Delete { .. }, None) => true,
                    (Operation::Put { payload }, Some(expected)) => payload == expected,
                    (Operation::Restore { payload }, Some(expected)) => payload == expected,
                    _ => false,
                };
            mutation_match &= same;
            events.push(json!({
                "entity": event.entity,
                "event_time": event.event_time,
                "payload_bytes": event.operation.payload().map_or(0, str::len),
                "payload_sha256": event.operation.payload().map(payload_sha),
            }));
        }
    }
    let ok = observed.request_id == expected.request_id && mutation_match;
    Check {
        ok,
        detail: json!({
            "expected_request_id": expected.request_id,
            "observed_request_id": observed.request_id,
            "expected_events": expected.mutations.len(),
            "observed_events": observed.events.len(),
            "events": events,
            "mutation_matches": mutation_match,
        }),
    }
}
