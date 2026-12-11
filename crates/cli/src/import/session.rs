//! Import session: chunk loop, receipts, checkpoints and lost-ACK reconciliation.

use std::io::Write;

use qoredb::{CommitRequest, Receipt, Store, StoreInfo};
use serde_json::json;

use crate::ingest::{self, BoundedLine, DEFAULT_MAX_LINE_BYTES};
use crate::output;

use super::cursor::{Cursor, CursorDir};
use super::identity::last_receipt_at;
use super::manifest::{Chunk, Manifest};
use super::report::Report;
use super::spool::Spool;
use super::{CHECKPOINT_BYTES, CHECKPOINT_LINES, Mode, Stop, store_error};

pub(super) struct Session<'a> {
    pub(super) manifest: Manifest,
    pub(super) cursor_dir: CursorDir,
    pub(super) store: Store,
    pub(super) info_before: StoreInfo,
    pub(super) report: &'a mut Report,
    pub(super) mode: Mode,
    pub(super) cursor: Cursor,
    pub(super) persisted: Cursor,
}

impl<'a> Session<'a> {
    pub(super) fn new(
        manifest: Manifest,
        cursor_dir: CursorDir,
        store: Store,
        info_before: StoreInfo,
        report: &'a mut Report,
        mode: Mode,
        cursor: Cursor,
    ) -> Self {
        let persisted = cursor.clone();
        Self {
            manifest,
            cursor_dir,
            store,
            info_before,
            report,
            mode,
            cursor,
            persisted,
        }
    }
}

impl Session<'_> {
    pub(super) fn execute(
        &mut self,
        limit: Option<u64>,
        err: &mut dyn Write,
    ) -> std::result::Result<(), Stop> {
        let result = self.run_chunks(limit, err);
        let mut visible = self.cursor.clone();
        let _ = visible.seal();
        self.report.cursor = Some(visible);
        self.report.persisted = Some(self.persisted.clone());
        let info = self.store.info();
        match info {
            Ok(info) => {
                self.report.head_after = Some(info.head);
                self.report.events_after = Some(info.events);
                self.report.logical_after = Some(info.logical_payload_bytes);
                let expected_head = self
                    .report
                    .head_before
                    .unwrap_or(0)
                    .saturating_add(self.report.stats.committed);
                let expected_events = self
                    .report
                    .events_before
                    .unwrap_or(0)
                    .saturating_add(self.report.stats.events_committed);
                let expected_logical = self
                    .report
                    .logical_before
                    .unwrap_or(0)
                    .saturating_add(self.report.stats.logical_payload_committed);
                let consistent = info.head == expected_head
                    && info.events == expected_events
                    && info.logical_payload_bytes == expected_logical;
                self.report.store_consistent = Some(consistent);
                if result.is_ok() && !consistent {
                    return Err(Stop::new(
                        "store_inconsistent",
                        format!(
                            "observed (head, events, logical payload) ({}, {}, {}) do not match the expected prefix ({}, {}, {})",
                            info.head,
                            info.events,
                            info.logical_payload_bytes,
                            expected_head,
                            expected_events,
                            expected_logical
                        ),
                    ));
                }
            }
            Err(error) => {
                self.report.store_consistent = Some(false);
                if result.is_ok() {
                    return Err(store_error(error));
                }
            }
        }
        self.report.done = self.cursor.status == "done";
        self.report.limited = result.is_ok() && !self.report.done && self.report.limited;
        result
    }

    fn run_chunks(
        &mut self,
        limit: Option<u64>,
        err: &mut dyn Write,
    ) -> std::result::Result<(), Stop> {
        let mut limited = false;
        loop {
            if self.cursor.status == "done" {
                break;
            }
            let index = self.cursor.chunk_index as usize;
            let Some(chunk) = self.manifest.chunks.get(index).cloned() else {
                return Err(Stop::new(
                    "cursor_manifest_mismatch",
                    "cursor points past the manifest's chunks",
                ));
            };
            let spool = Spool::verify(&self.cursor_dir, &self.manifest.source_dir, &chunk, index)?;
            self.report.stats.chunks_verified += 1;
            self.report.stats.source_bytes_verified = self
                .report
                .stats
                .source_bytes_verified
                .saturating_add(chunk.bytes);
            self.report.stats.spooled_bytes =
                self.report.stats.spooled_bytes.saturating_add(chunk.bytes);
            output::progress(
                err,
                &json!({"progress": {
                    "phase": "chunk_verified",
                    "chunk_index": index,
                    "chunk_file": chunk.file,
                    "chunk_bytes": chunk.bytes,
                    "chunk_sha256": chunk.sha256,
                }}),
            );
            spool.check_boundary(&self.cursor_dir, self.cursor.byte_offset)?;
            if self.mode == Mode::Resume && self.cursor.ack_head < self.info_before.head {
                self.reconcile_lost_ack(&spool, index, err)?;
            }
            if self.process_chunk(&spool, &chunk, index, limit, err)? {
                limited = true;
                break;
            }
            drop(spool);
        }
        self.report.limited = limited;
        Ok(())
    }

    /// Returns true when `--limit` stopped the chunk mid-way.
    fn process_chunk(
        &mut self,
        spool: &Spool,
        chunk: &Chunk,
        index: usize,
        limit: Option<u64>,
        err: &mut dyn Write,
    ) -> std::result::Result<bool, Stop> {
        let mut reader = spool.reader_at(&self.cursor_dir, self.cursor.byte_offset)?;
        let mut buffer = Vec::with_capacity(64 * 1024);
        let mut consumed = self.cursor.byte_offset;
        let mut line_no = self.cursor.physical_line;
        let mut since_bytes = 0u64;
        let mut since_lines = 0u64;
        let mut limit_hit = false;
        let prefix = format!("{}/{}", self.manifest.namespace, index);
        loop {
            let before = consumed;
            let line = ingest::read_bounded(
                &mut reader,
                &mut buffer,
                DEFAULT_MAX_LINE_BYTES,
                &mut consumed,
            )
            .map_err(|error| Stop::new("read_error", format!("chunk read failed: {error}")))?;
            match line {
                BoundedLine::Eof => break,
                BoundedLine::TooLong => {
                    self.report.stats.lines += 1;
                    return Err(Stop::new(
                        "line_too_long",
                        format!(
                            "chunk {:?} line {} exceeds {} bytes",
                            chunk.file,
                            line_no + 1,
                            DEFAULT_MAX_LINE_BYTES
                        ),
                    ));
                }
                BoundedLine::Line => {
                    line_no += 1;
                    self.report.stats.lines += 1;
                    since_bytes += consumed - before;
                    since_lines += 1;
                    if buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
                        buffer.drain(..3);
                    }
                    if buffer.iter().all(|byte| byte.is_ascii_whitespace()) {
                        self.report.stats.blank_lines += 1;
                    } else {
                        self.report.stats.records += 1;
                        let (request, _) = ingest::parse_request(&buffer, line_no, Some(&prefix))
                            .map_err(|error| {
                            Stop::new(
                                "invalid_line",
                                format!("chunk {:?} line {}: {error}", chunk.file, line_no),
                            )
                        })?;
                        let receipt = self.store.commit(&request).map_err(store_error)?;
                        self.apply_receipt(&request, receipt)?;
                    }
                }
            }
            if since_bytes >= CHECKPOINT_BYTES || since_lines >= CHECKPOINT_LINES {
                self.cursor.byte_offset = consumed;
                self.cursor.physical_line = line_no;
                self.checkpoint(err, "cadence")?;
                since_bytes = 0;
                since_lines = 0;
            }
            if limit.is_some_and(|limit| self.report.stats.committed >= limit) {
                if consumed == chunk.bytes {
                    limit_hit = true;
                    break;
                }
                self.cursor.byte_offset = consumed;
                self.cursor.physical_line = line_no;
                self.checkpoint(err, "limit")?;
                return Ok(true);
            }
        }
        if consumed != chunk.bytes {
            return Err(Stop::new(
                "chunk_size_mismatch",
                format!(
                    "chunk {:?} ended at {} bytes but was verified at {}",
                    chunk.file, consumed, chunk.bytes
                ),
            ));
        }
        self.cursor.chunk_index += 1;
        self.cursor.byte_offset = 0;
        self.cursor.physical_line = 0;
        if self.cursor.chunk_index as usize == self.manifest.chunks.len() {
            self.cursor.status = "done".to_string();
        }
        self.report.stats.chunks_completed += 1;
        self.checkpoint(err, "chunk_complete")?;
        Ok(limit_hit)
    }

    fn apply_receipt(
        &mut self,
        request: &CommitRequest,
        receipt: Receipt,
    ) -> std::result::Result<(), Stop> {
        if receipt.store_id != self.info_before.store_id {
            return Err(Stop::new(
                "store_changed",
                "receipt belongs to a different store",
            ));
        }
        if usize::from(receipt.events) != request.mutations.len() {
            return Err(Stop::new(
                "receipt_mismatch",
                format!(
                    "receipt reports {} event(s) for {} mutation(s)",
                    receipt.events,
                    request.mutations.len()
                ),
            ));
        }
        if receipt.sequence <= self.info_before.head {
            self.report.stats.replayed += 1;
            if self.mode == Mode::Resume {
                let expected = self.cursor.ack_head.checked_add(1).ok_or_else(|| {
                    Stop::new("counter_overflow", "acknowledged head is exhausted")
                })?;
                if receipt.sequence != expected {
                    return Err(Stop::new(
                        "replay_out_of_order",
                        format!(
                            "replayed receipt sequence {} does not continue {}",
                            receipt.sequence, self.cursor.ack_head
                        ),
                    ));
                }
                self.cursor.ack_head = receipt.sequence;
                self.cursor.ack_events = self
                    .cursor
                    .ack_events
                    .checked_add(u64::from(receipt.events))
                    .ok_or_else(|| {
                        Stop::new("counter_overflow", "acknowledged events are exhausted")
                    })?;
                self.cursor.last_request_id = Some(request.request_id.clone());
                if receipt.sequence == self.info_before.head
                    && self.cursor.ack_events != self.info_before.events
                {
                    return Err(Stop::new(
                        "receipt_events_mismatch",
                        "replayed prefix does not reconcile with the store's event count",
                    ));
                }
            }
            return Ok(());
        }
        let expected = self
            .cursor
            .ack_head
            .checked_add(1)
            .ok_or_else(|| Stop::new("counter_overflow", "acknowledged head is exhausted"))?;
        if receipt.sequence != expected {
            return Err(Stop::new(
                "sequence_gap",
                format!(
                    "new receipt sequence {} is not the expected {}",
                    receipt.sequence, expected
                ),
            ));
        }
        self.report.stats.committed += 1;
        self.report.stats.events_committed = self
            .report
            .stats
            .events_committed
            .checked_add(u64::from(receipt.events))
            .ok_or_else(|| Stop::new("counter_overflow", "committed events are exhausted"))?;
        let payload_bytes: usize = request
            .mutations
            .iter()
            .filter_map(|mutation| mutation.operation.payload())
            .map(str::len)
            .sum();
        self.report.stats.logical_payload_committed = self
            .report
            .stats
            .logical_payload_committed
            .checked_add(payload_bytes as u64)
            .ok_or_else(|| {
                Stop::new("counter_overflow", "committed logical payload is exhausted")
            })?;
        self.report
            .stats
            .first_new_sequence
            .get_or_insert(receipt.sequence);
        self.report.stats.last_new_sequence = Some(receipt.sequence);
        self.cursor.ack_head = receipt.sequence;
        self.cursor.ack_events = self
            .cursor
            .ack_events
            .checked_add(u64::from(receipt.events))
            .ok_or_else(|| Stop::new("counter_overflow", "acknowledged events are exhausted"))?;
        self.cursor.last_request_id = Some(request.request_id.clone());
        Ok(())
    }

    fn checkpoint(&mut self, err: &mut dyn Write, reason: &str) -> std::result::Result<(), Stop> {
        if self.cursor.ack_head > 0 {
            let (request_id, digest) =
                last_receipt_at(&self.store, &self.info_before, self.cursor.ack_head)?.ok_or_else(
                    || {
                        Stop::new(
                            "receipt_mismatch",
                            "the acknowledged transaction disappeared from the store",
                        )
                    },
                )?;
            if self.cursor.last_request_id.as_deref() != Some(request_id.as_str()) {
                return Err(Stop::new(
                    "receipt_mismatch",
                    "the transaction at the acknowledged head has another request ID",
                ));
            }
            self.cursor.last_request_id = Some(request_id);
            if self.cursor.ack_head == self.persisted.ack_head
                && let Some(previous) = &self.persisted.last_receipt_digest
                && previous != &digest
            {
                return Err(Stop::new(
                    "receipt_mismatch",
                    "the transaction at the acknowledged head changed during the run",
                ));
            }
            self.cursor.last_receipt_digest = Some(digest);
        } else {
            self.cursor.last_request_id = None;
            self.cursor.last_receipt_digest = None;
        }
        self.cursor_dir.write(&mut self.cursor)?;
        self.persisted = self.cursor.clone();
        self.report.cursor = Some(self.cursor.clone());
        self.report.persisted = Some(self.persisted.clone());
        self.report.stats.checkpoints += 1;
        output::progress(
            err,
            &json!({"progress": {
                "phase": "checkpoint",
                "reason": reason,
                "chunk_index": self.cursor.chunk_index,
                "byte_offset": self.cursor.byte_offset,
                "physical_line": self.cursor.physical_line,
                "ack_head": self.cursor.ack_head,
                "committed": self.report.stats.committed,
                "replayed": self.report.stats.replayed,
            }}),
        );
        Ok(())
    }
}
