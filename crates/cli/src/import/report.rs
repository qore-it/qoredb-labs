//! Stable import summary JSON.

use std::time::Duration;

use serde_json::{Value, json};

use super::CHECKPOINT_BYTES;
use super::CHECKPOINT_LINES;
use super::MAX_LINE_BYTES;
use super::MAX_REPLAY_TRANSACTIONS;
use super::cursor::Cursor;
use super::manifest::{MAX_CHUNK_BYTES, MAX_CHUNKS, MAX_MANIFEST_BYTES, MAX_TOTAL_BYTES};

#[derive(Default)]
pub struct Stats {
    pub lines: u64,
    pub records: u64,
    pub blank_lines: u64,
    pub committed: u64,
    pub replayed: u64,
    pub events_committed: u64,
    pub chunks_verified: u64,
    pub chunks_completed: u64,
    pub source_bytes_verified: u64,
    pub spooled_bytes: u64,
    pub logical_payload_committed: u64,
    pub checkpoints: u64,
    pub first_new_sequence: Option<u64>,
    pub last_new_sequence: Option<u64>,
}

pub struct Report {
    pub root: String,
    pub manifest: String,
    pub cursor_dir: String,
    pub start: bool,
    pub limit: Option<u64>,
    pub namespace: Option<String>,
    pub manifest_sha256: Option<String>,
    pub manifest_bytes: Option<u64>,
    pub source_dir: Option<String>,
    pub store_id: Option<String>,
    pub started: bool,
    pub resumed: bool,
    pub chunks_total: usize,
    pub head_before: Option<u64>,
    pub head_after: Option<u64>,
    pub events_before: Option<u64>,
    pub events_after: Option<u64>,
    pub logical_before: Option<u64>,
    pub logical_after: Option<u64>,
    pub store_consistent: Option<bool>,
    pub cursor: Option<Cursor>,
    pub persisted: Option<Cursor>,
    pub done: bool,
    pub limited: bool,
    pub replay_window: u64,
    pub replay_window_bytes: u64,
    pub stats: Stats,
    pub error: Option<(String, String)>,
    pub elapsed: Duration,
}

impl Report {
    pub fn new(
        root: &str,
        manifest: &str,
        cursor_dir: &str,
        start: bool,
        limit: Option<u64>,
    ) -> Self {
        Self {
            root: root.to_string(),
            manifest: manifest.to_string(),
            cursor_dir: cursor_dir.to_string(),
            start,
            limit,
            namespace: None,
            manifest_sha256: None,
            manifest_bytes: None,
            source_dir: None,
            store_id: None,
            started: false,
            resumed: false,
            chunks_total: 0,
            head_before: None,
            head_after: None,
            events_before: None,
            events_after: None,
            logical_before: None,
            logical_after: None,
            store_consistent: None,
            cursor: None,
            persisted: None,
            done: false,
            limited: false,
            replay_window: 0,
            replay_window_bytes: 0,
            stats: Stats::default(),
            error: None,
            elapsed: Duration::ZERO,
        }
    }

    pub fn refuse(&mut self, class: &str, message: &str) {
        self.error = Some((class.to_string(), message.to_string()));
    }

    pub fn verdict(&self) -> &'static str {
        if self.error.is_some() {
            "refused"
        } else if self.done {
            "complete"
        } else {
            "in_progress"
        }
    }

    pub fn json(&self) -> Value {
        let rate = if self.elapsed.as_secs_f64() > 0.0 {
            self.stats.committed as f64 / self.elapsed.as_secs_f64()
        } else {
            0.0
        };
        json!({
            "command": "import",
            "verdict": self.verdict(),
            "root": self.root,
            "manifest": self.manifest,
            "cursor_dir": self.cursor_dir,
            "source_dir": self.source_dir,
            "namespace": self.namespace,
            "manifest_sha256": self.manifest_sha256,
            "manifest_bytes": self.manifest_bytes,
            "store_id": self.store_id,
            "start": {
                "requested": self.start,
                "started": self.started,
                "resumed": self.resumed,
            },
            "limit": self.limit,
            "done": self.done,
            "limited": self.limited,
            "chunks": {
                "total": self.chunks_total,
                "verified_this_run": self.stats.chunks_verified,
                "completed_this_run": self.stats.chunks_completed,
            },
            "progress": {
                "lines": self.stats.lines,
                "records": self.stats.records,
                "blank_lines": self.stats.blank_lines,
                "committed": self.stats.committed,
                "replayed": self.stats.replayed,
                "events_committed": self.stats.events_committed,
                "first_new_sequence": self.stats.first_new_sequence,
                "last_new_sequence": self.stats.last_new_sequence,
                "checkpoints": self.stats.checkpoints,
                "replay_window": self.replay_window,
                "replay_window_bytes": self.replay_window_bytes,
            },
            "bytes": {
                "declared_raw_verified": self.stats.source_bytes_verified,
                "declared_raw_spooled": self.stats.spooled_bytes,
                "store_logical_payload_before": self.logical_before,
                "store_logical_payload_after": self.logical_after,
                "store_logical_payload_delta": logical_delta(self.logical_before, self.logical_after),
                "logical_payload_committed": self.stats.logical_payload_committed,
                "distinction": "declared_raw_* are manifest raw chunk bytes verified on the spool; store_logical_* are the engine's cumulative put/restore payload bytes, excluding JSON framing, request IDs and tombstone reasons",
            },
            "head_before": self.head_before,
            "head_after": self.head_after,
            "events_before": self.events_before,
            "events_after": self.events_after,
            "store_consistent": self.store_consistent,
            "cursor": self.cursor.as_ref().map(cursor_value).unwrap_or(Value::Null),
            "cursor_persisted": self.persisted.as_ref().map(cursor_value).unwrap_or(Value::Null),
            "limits": {
                "manifest_bytes": MAX_MANIFEST_BYTES,
                "chunks": MAX_CHUNKS,
                "chunk_bytes": MAX_CHUNK_BYTES,
                "total_declared_bytes": MAX_TOTAL_BYTES,
                "line_bytes": MAX_LINE_BYTES,
                "checkpoint_bytes": CHECKPOINT_BYTES,
                "checkpoint_lines": CHECKPOINT_LINES,
                "replay_transactions": MAX_REPLAY_TRANSACTIONS,
                "replay_bytes": CHECKPOINT_BYTES + MAX_LINE_BYTES as u64,
            },
            "elapsed_ms": self.elapsed.as_millis() as u64,
            "commits_per_second": rate,
            "error": self.error.as_ref().map(|(class, message)| json!({
                "class": class,
                "message": message,
            })),
            "claim": "Each chunk is size/SHA-256 verified on a private spool before its first line commits; completed chunks are never re-read. The cursor is a durable importer checkpoint, not an independent database authority. This is not a 10 TB, retention or capacity qualification.",
            "assumptions": [
                "manifest chunk order and basenames are part of request-ID identity; do not reorder or rename chunks for an existing cursor",
                "the manifest parent directory is a trusted, flat, regular-file source with normalized NDJSON",
                "the store is expected to be advanced by this importer while a cursor is active; unrelated concurrent writers can grow the prefix and are detected by the bounded replay window or the final store check",
                "a cursor that is behind the store is only replayed within the bounded checkpoint window and must match the active chunk's next lines",
            ],
        })
    }
}

fn cursor_value(cursor: &Cursor) -> Value {
    serde_json::to_value(cursor).unwrap_or(Value::Null)
}

fn logical_delta(before: Option<u64>, after: Option<u64>) -> Option<u64> {
    Some(after?.saturating_sub(before?))
}
