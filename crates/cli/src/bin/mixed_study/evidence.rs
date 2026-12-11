//! Byte-capped NDJSON per-operation evidence.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use serde_json::Value;

use super::Result;

pub struct Evidence {
    path: PathBuf,
    writer: BufWriter<File>,
    limit: u64,
    used: u64,
    lines: u64,
    dropped: u64,
    error: Option<String>,
}

pub struct EvidenceReport {
    pub path: String,
    pub lines: u64,
    pub bytes: u64,
    pub capped: bool,
    pub dropped: u64,
    pub error: Option<String>,
}

impl Evidence {
    pub fn new(path: PathBuf, file: File, limit: u64) -> Self {
        Self {
            path,
            writer: BufWriter::new(file),
            limit,
            used: 0,
            lines: 0,
            dropped: 0,
            error: None,
        }
    }

    pub fn record(&mut self, value: &Value) {
        if self.limit == 0 || self.used >= self.limit {
            self.dropped += 1;
            return;
        }
        let Ok(mut text) = serde_json::to_vec(value) else {
            self.dropped += 1;
            return;
        };
        text.push(b'\n');
        let bytes = text.len() as u64;
        if self.used.saturating_add(bytes) > self.limit {
            self.dropped += 1;
            return;
        }
        if let Err(error) = self.writer.write_all(&text) {
            self.error = Some(error.to_string());
            self.dropped += 1;
            return;
        }
        self.used += bytes;
        self.lines += 1;
    }

    pub fn finish(mut self) -> Result<EvidenceReport> {
        let flush = self.writer.flush();
        if let Err(error) = flush
            && self.error.is_none()
        {
            self.error = Some(error.to_string());
        }
        Ok(EvidenceReport {
            path: self.path.display().to_string(),
            lines: self.lines,
            bytes: self.used,
            capped: self.dropped > 0,
            dropped: self.dropped,
            error: self.error,
        })
    }
}
