//! Strict durable import cursor schema and payload checksum.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::import::Stop;
use crate::import::manifest::encode_hex;

use super::SCHEMA;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub schema: String,
    pub manifest_sha256: String,
    pub manifest_bytes: u64,
    pub namespace: String,
    pub store_id: String,
    pub chunk_count: u64,
    pub chunk_index: u64,
    pub byte_offset: u64,
    pub physical_line: u64,
    pub ack_head: u64,
    pub ack_events: u64,
    pub last_request_id: Option<String>,
    /// Importer receipt identity of the transaction at `ack_head`, decoded by
    /// the engine feed at that pinned sequence.
    pub last_receipt_digest: Option<String>,
    /// SHA-256 over this cursor's serialized fields with this field blank.
    pub state_checksum: String,
    pub status: String,
}

impl Cursor {
    pub fn validate_shape(&self) -> Result<(), Stop> {
        if self.schema != SCHEMA {
            return Err(Stop::new(
                "cursor_invalid",
                format!("cursor schema must be {SCHEMA:?}"),
            ));
        }
        if !is_lower_hex(&self.manifest_sha256, 64) {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor manifest_sha256 must be 64 lowercase hex characters",
            ));
        }
        if !is_lower_hex(&self.store_id, 32) {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor store_id must be 32 lowercase hex characters",
            ));
        }
        if !is_lower_hex(&self.state_checksum, 64) {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor state_checksum must be 64 lowercase hex characters",
            ));
        }
        if self.compute_checksum().as_deref() != Some(self.state_checksum.as_str()) {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor payload checksum does not match",
            ));
        }
        if self.namespace.is_empty() {
            return Err(Stop::new("cursor_invalid", "cursor namespace is empty"));
        }
        match self.status.as_str() {
            "in_progress" | "done" => {}
            _ => {
                return Err(Stop::new(
                    "cursor_invalid",
                    "cursor status must be in_progress or done",
                ));
            }
        }
        if self.chunk_index > self.chunk_count {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor chunk_index is beyond chunk_count",
            ));
        }
        if self.status == "done"
            && (self.chunk_index != self.chunk_count
                || self.byte_offset != 0
                || self.physical_line != 0)
        {
            return Err(Stop::new(
                "cursor_invalid",
                "a done cursor must point past the last chunk with zero offset",
            ));
        }
        if self.status == "in_progress" && self.chunk_index == self.chunk_count {
            return Err(Stop::new(
                "cursor_invalid",
                "an in-progress cursor must name an active chunk",
            ));
        }
        if self.byte_offset == 0 && self.physical_line != 0 {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor physical_line is nonzero at byte offset zero",
            ));
        }
        if self.physical_line > self.byte_offset {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor physical_line exceeds the byte offset",
            ));
        }
        if self.ack_head == 0 && self.last_request_id.is_some() {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor last_request_id is set at ack_head zero",
            ));
        }
        if self.ack_head > 0 && self.last_request_id.is_none() {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor last_request_id is missing for a nonzero ack_head",
            ));
        }
        match (&self.last_request_id, &self.last_receipt_digest) {
            (None, None) => {}
            (Some(_), Some(digest)) if is_lower_hex(digest, 64) => {}
            _ => {
                return Err(Stop::new(
                    "cursor_invalid",
                    "cursor last_request_id and last_receipt_digest must both be set, with a 64 hex digest",
                ));
            }
        }
        if self.ack_head == 0 && self.ack_events != 0 {
            return Err(Stop::new(
                "cursor_invalid",
                "cursor ack_events is nonzero at ack_head zero",
            ));
        }
        Ok(())
    }

    fn compute_checksum(&self) -> Option<String> {
        let mut copy = self.clone();
        copy.state_checksum = String::new();
        let bytes = serde_json::to_vec(&copy).ok()?;
        let mut hasher = Sha256::new();
        hasher.update(b"qoredb/import-cursor-checksum/v1\0");
        hasher.update(&bytes);
        Some(encode_hex(&hasher.finalize()))
    }

    pub fn seal(&mut self) -> Result<(), Stop> {
        self.state_checksum = self.compute_checksum().ok_or_else(|| {
            Stop::new(
                "cursor_write_failed",
                "cannot serialize cursor for checksum",
            )
        })?;
        Ok(())
    }
}

fn is_lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_rejects_unknown_fields_and_inconsistent_progress() {
        let mut valid = Cursor {
            schema: SCHEMA.into(),
            manifest_sha256: "a".repeat(64),
            manifest_bytes: 1,
            namespace: "ns".into(),
            store_id: "b".repeat(32),
            chunk_count: 2,
            chunk_index: 1,
            byte_offset: 10,
            physical_line: 2,
            ack_head: 3,
            ack_events: 4,
            last_request_id: Some("tx".into()),
            last_receipt_digest: Some("c".repeat(64)),
            state_checksum: String::new(),
            status: "in_progress".into(),
        };
        valid.seal().unwrap();
        valid.validate_shape().unwrap();

        let mut bad = valid.clone();
        bad.physical_line = 11;
        assert!(bad.validate_shape().is_err());

        let mut bad = valid.clone();
        bad.status = "done".into();
        assert!(bad.validate_shape().is_err());

        let mut bad = valid.clone();
        bad.ack_events = 5;
        assert!(bad.validate_shape().is_err());

        let json = serde_json::to_string(&valid).unwrap();
        let unknown = json.replace("\"namespace\"", "\"extra\":0,\"namespace\"");
        assert!(serde_json::from_str::<Cursor>(&unknown).is_err());
    }
}
