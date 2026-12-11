//! Lost-acknowledgement reconciliation against the active chunk's next lines.

use std::io::Write;

use qoredb::{CommitRequest, Cut, PageLimits};
use serde_json::json;

use crate::ingest::{self, BoundedLine, DEFAULT_MAX_LINE_BYTES};
use crate::output;

use super::session::Session;
use super::spool::Spool;
use super::{CHECKPOINT_BYTES, MAX_LINE_BYTES, MAX_REPLAY_TRANSACTIONS, Stop, store_error};

impl Session<'_> {
    pub(super) fn reconcile_lost_ack(
        &mut self,
        spool: &Spool,
        index: usize,
        err: &mut dyn Write,
    ) -> std::result::Result<(), Stop> {
        let tail = self.info_before.head - self.cursor.ack_head;
        self.report.replay_window = tail;
        if tail > MAX_REPLAY_TRANSACTIONS {
            return Err(Stop::new(
                "replay_window_too_large",
                format!("{tail} unacknowledged transactions exceed the replay bound"),
            ));
        }
        let remaining = spool.bytes - self.cursor.byte_offset;
        if tail > remaining {
            return Err(Stop::new(
                "replay_window_exceeds_chunk",
                "the store is further ahead than the active chunk can replay",
            ));
        }
        let mut reader = spool.reader_at(&self.cursor_dir, self.cursor.byte_offset)?;
        let mut buffer = Vec::new();
        let start_offset = self.cursor.byte_offset;
        let mut consumed = self.cursor.byte_offset;
        let mut line_no = self.cursor.physical_line;
        let prefix = format!("{}/{}", self.manifest.namespace, index);
        let mut expected: Vec<CommitRequest> = Vec::with_capacity(tail as usize);
        while (expected.len() as u64) < tail {
            match ingest::read_bounded(
                &mut reader,
                &mut buffer,
                DEFAULT_MAX_LINE_BYTES,
                &mut consumed,
            )
            .map_err(|error| Stop::new("read_error", error.to_string()))?
            {
                BoundedLine::Eof => {
                    return Err(Stop::new(
                        "lost_ack_unmatched",
                        "the store is ahead of the cursor but the active chunk has no next line",
                    ));
                }
                BoundedLine::TooLong => {
                    return Err(Stop::new(
                        "lost_ack_unmatched",
                        "an unacknowledged line exceeds the line limit",
                    ));
                }
                BoundedLine::Line => {
                    if consumed - start_offset > CHECKPOINT_BYTES + MAX_LINE_BYTES as u64 {
                        return Err(Stop::new(
                            "replay_window_too_large",
                            "the unacknowledged prefix exceeds one checkpoint window",
                        ));
                    }
                    line_no += 1;
                    if buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
                        buffer.drain(..3);
                    }
                    if buffer.iter().all(|byte| byte.is_ascii_whitespace()) {
                        continue;
                    }
                    let (request, _) = ingest::parse_request(&buffer, line_no, Some(&prefix))
                        .map_err(|error| {
                            Stop::new(
                                "lost_ack_unmatched",
                                format!("an unacknowledged line is not a request: {error}"),
                            )
                        })?;
                    expected.push(request);
                }
            }
        }
        self.report.replay_window_bytes = consumed - start_offset;
        let cut = Cut {
            store_id: self.info_before.store_id,
            sequence: self.info_before.head,
        };
        let mut after = self.cursor.ack_head;
        let mut matched = 0usize;
        while matched < expected.len() {
            let page = self
                .store
                .feed(
                    cut,
                    after,
                    PageLimits {
                        rows: 32,
                        bytes: 32 * 1024 * 1024,
                        examined: 64,
                    },
                )
                .map_err(store_error)?;
            if page.items.is_empty() {
                return Err(Stop::new(
                    "lost_ack_unmatched",
                    "the store feed ended before the replayed prefix",
                ));
            }
            for transaction in page.items {
                if transaction.sequence != after + 1 {
                    return Err(Stop::new(
                        "lost_ack_unmatched",
                        "the store feed is not contiguous",
                    ));
                }
                after = transaction.sequence;
                let request = &expected[matched];
                if transaction.request_id != request.request_id
                    || transaction.events.len() != request.mutations.len()
                    || !transaction.events.iter().zip(&request.mutations).all(
                        |(event, mutation)| {
                            event.entity == mutation.entity
                                && event.operation == mutation.operation
                                && event.event_time == mutation.event_time
                        },
                    )
                {
                    return Err(Stop::new(
                        "lost_ack_conflict",
                        "transactions ahead of the cursor do not match the active chunk's next lines",
                    ));
                }
                matched += 1;
            }
        }
        output::progress(
            err,
            &json!({"progress": {
                "phase": "lost_ack_reconciled",
                "transactions": tail,
            }}),
        );
        Ok(())
    }
}
