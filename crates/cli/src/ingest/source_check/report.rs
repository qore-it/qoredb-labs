//! Source-check counters and the stable JSON summary.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::MAX_REPORTED_ERRORS;

pub(super) struct Report<'a> {
    pub(super) input: &'a str,
    pub(super) max_bytes: u64,
    pub(super) max_line: usize,
    pub(super) source_bytes: Option<u64>,
    pub(super) input_bytes: u64,
    pub(super) input_complete: bool,
    pub(super) sha256: Option<String>,
    pub(super) stable: bool,
    pub(super) changed: Vec<&'static str>,
    pub(super) refusal: Option<(&'static str, String)>,
    pub(super) counters: Counters,
    pub(super) elapsed: Duration,
}

#[derive(Default)]
pub(super) struct Counters {
    pub(super) lines: u64,
    pub(super) records: u64,
    pub(super) blank_lines: u64,
    pub(super) valid_records: u64,
    pub(super) parse_failures: u64,
    pub(super) shape_failures: u64,
    pub(super) oversized_lines: u64,
    pub(super) invalid_records: u64,
    pub(super) candidate_payload_bytes: u64,
    pub(super) candidate_events: u64,
    pub(super) explicit_ids: u64,
    pub(super) generated_ids: u64,
    pub(super) errors: Vec<Value>,
}

impl<'a> Report<'a> {
    pub(super) fn new(input: &'a str, max_bytes: u64, max_line: usize) -> Self {
        Self {
            input,
            max_bytes,
            max_line,
            source_bytes: None,
            input_bytes: 0,
            input_complete: false,
            sha256: None,
            stable: false,
            changed: Vec::new(),
            refusal: None,
            counters: Counters::default(),
            elapsed: Duration::ZERO,
        }
    }

    pub(super) fn refuse(&mut self, class: &'static str, message: String) -> String {
        self.refusal = Some((class, message.clone()));
        message
    }

    pub(super) fn push_error(&mut self, line: u64, class: &'static str, message: String) {
        if self.counters.errors.len() < MAX_REPORTED_ERRORS {
            self.counters.errors.push(json!({
                "line": line,
                "class": class,
                "error": message,
            }));
        }
    }

    pub(super) fn verdict(&self) -> &'static str {
        if self.refusal.is_some() {
            "refused"
        } else if self.counters.invalid_records > 0 || !self.sha256_complete() {
            "shape_invalid"
        } else {
            "shape_valid"
        }
    }

    fn malformed_records(&self) -> u64 {
        self.counters
            .parse_failures
            .saturating_add(self.counters.shape_failures)
    }

    fn sha256_complete(&self) -> bool {
        self.input_complete
            && self.stable
            && self.sha256.is_some()
            && self.source_bytes == Some(self.input_bytes)
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "command": "source-check",
            "input": self.input,
            "verdict": self.verdict(),
            "claim": "read-only structural preflight; not a 10 TB, retention, durability, or capacity qualification",
            "limits": {
                "max_bytes": self.max_bytes,
                "max_line_bytes": self.max_line,
            },
            "bytes": {
                "source": self.source_bytes,
                "read": self.input_bytes,
                "candidate_logical_payload": self.counters.candidate_payload_bytes,
            },
            "frames": {
                "lines": self.counters.lines,
                "records": self.counters.records,
                "blank": self.counters.blank_lines,
                "valid": self.counters.valid_records,
                "malformed": self.malformed_records(),
                "parse_failures": self.counters.parse_failures,
                "shape_failures": self.counters.shape_failures,
                "oversized": self.counters.oversized_lines,
                "invalid": self.counters.invalid_records,
            },
            "candidates": {
                "transactions": self.counters.valid_records,
                "events": self.counters.candidate_events,
            },
            "request_ids": {
                "explicit": self.counters.explicit_ids,
                "generated": self.counters.generated_ids,
            },
            "sha256": self.sha256,
            "input_complete": self.input_complete,
            "sha256_complete": self.sha256_complete(),
            "source": {
                "regular_file": self.source_bytes.is_some(),
                "stable": self.stable,
                "changed": self.changed,
            },
            "errors": self.counters.errors,
            "errors_reported": self.counters.errors.len(),
            "errors_truncated": self.counters.invalid_records > self.counters.errors.len() as u64,
            "refusal": self.refusal.as_ref().map(|(class, message)| {
                json!({"class": class, "message": message})
            }),
            "scope": {
                "validated": [
                    "UTF-8 and strict JSON schema",
                    "engine request and mutation shape",
                    "line and byte caps",
                    "held source identity stability",
                    "streamed SHA-256 of consumed bytes",
                ],
                "not_validated": [
                    "duplicate request IDs or request conflicts",
                    "existing store state",
                    "entity history such as restore legality",
                    "global entity uniqueness",
                    "retention or acknowledged durable work",
                    "10 TB capacity",
                ],
            },
            "elapsed_ms": self.elapsed.as_millis() as u64,
        })
    }
}
