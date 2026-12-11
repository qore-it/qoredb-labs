//! Read and write operation handlers for the single owner.

use std::time::Instant;

use qoredb::{PageLimits, Selector, Store};
use serde_json::{Value, json};

use super::{Executor, FEED_ROWS, RANGE_ROWS, SlotOutcome};
use crate::mixed_study::compare::{self, payload_sha};
use crate::mixed_study::fixture::EPOCH_BASE;
use crate::mixed_study::{Result, elapsed_ns};

impl Executor {
    pub(super) fn do_pin(&mut self, store: &Store) -> (u64, SlotOutcome) {
        let started = Instant::now();
        let result = store.pin(None);
        let service = elapsed_ns(started);
        match result {
            Ok(cut) => {
                self.current_cut = Some(cut);
                let identity_ok = cut.store_id == self.store_id;
                if !identity_ok {
                    self.audit.identity_mismatch += 1;
                }
                (
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: identity_ok,
                        error: None,
                        detail: json!({
                            "cut_sequence": cut.sequence,
                            "store_id": cut.store_id.to_string(),
                            "identity_ok": identity_ok,
                        }),
                    },
                )
            }
            Err(error) => (service, failed(error.to_string(), json!({}))),
        }
    }

    pub(super) fn do_write(&mut self, store: &mut Store, cycle: u64) -> Result<(u64, SlotOutcome)> {
        let request = self.model.fixture().write_request(cycle);
        let payload = request.mutations[0]
            .operation
            .payload()
            .unwrap_or_default()
            .to_string();
        let expected_sequence = self.last_sequence.saturating_add(1);
        let started = Instant::now();
        let result = store.commit(&request);
        let service = elapsed_ns(started);
        match result {
            Ok(receipt) => {
                let contract_ok = receipt.store_id == self.store_id
                    && receipt.sequence == expected_sequence
                    && receipt.events == 1;
                if !contract_ok {
                    self.audit.identity_mismatch += 1;
                }
                if receipt.sequence == expected_sequence {
                    if let Err(error) = self.model.record_commit(receipt.sequence, cycle) {
                        if self.stop.is_none() {
                            self.stop = Some("protocol_error");
                        }
                        return Err(error);
                    }
                    self.last_sequence = receipt.sequence;
                    self.committed_writes += 1;
                    self.committed_bytes = self
                        .committed_bytes
                        .saturating_add(self.options.write_bytes as u64);
                } else if self.stop.is_none() {
                    self.stop = Some("protocol_error");
                }
                Ok((
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: contract_ok,
                        error: None,
                        detail: json!({
                            "request_id": request.request_id,
                            "payload_bytes": payload.len(),
                            "payload_sha256": payload_sha(&payload),
                            "sequence": receipt.sequence,
                            "expected_sequence": expected_sequence,
                            "events": receipt.events,
                        }),
                    },
                ))
            }
            Err(error) => Ok((service, failed(error.to_string(), json!({"cycle": cycle})))),
        }
    }

    pub(super) fn do_latest(&mut self, store: &Store, cycle: u64) -> Result<(u64, SlotOutcome)> {
        let Some(cut) = self.current_cut else {
            return Ok((0, missing_cut()));
        };
        let index = (cycle % self.options.entities as u64) as usize;
        let entity = self.model.fixture().entity(index);
        let harness = Instant::now();
        let expected = self.model.expected_latest(index, cut.sequence)?;
        self.harness_ns = self.harness_ns.saturating_add(elapsed_ns(harness));
        let started = Instant::now();
        let result = store.point(cut, &entity, Selector::Latest);
        let service = elapsed_ns(started);
        match result {
            Ok(observed) => {
                let check = compare::check_version(&entity, &observed, &expected);
                self.audit.latest_checked += 1;
                if !check.ok {
                    self.audit.latest_mismatch += 1;
                    self.fail(json!({
                        "op": "point_latest",
                        "cut": cut.sequence,
                        "detail": check.detail
                    }));
                }
                Ok((
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: check.ok,
                        error: None,
                        detail: json!({"cut_sequence": cut.sequence, "check": check.detail}),
                    },
                ))
            }
            Err(error) => Ok((
                service,
                failed(error.to_string(), json!({"entity": entity})),
            )),
        }
    }

    pub(super) fn do_temporal(&mut self, store: &Store, cycle: u64) -> Result<(u64, SlotOutcome)> {
        let Some(cut) = self.current_cut else {
            return Ok((0, missing_cut()));
        };
        let index = (cycle % self.options.entities as u64) as usize;
        let entity = self.model.fixture().entity(index);
        let event_time = EPOCH_BASE + cut.sequence.saturating_sub(cycle % 7) as i64;
        let harness = Instant::now();
        let expected = self
            .model
            .expected_temporal(index, cut.sequence, event_time)?;
        self.harness_ns = self.harness_ns.saturating_add(elapsed_ns(harness));
        let started = Instant::now();
        let result = store.point(cut, &entity, Selector::EventTime(event_time));
        let service = elapsed_ns(started);
        match result {
            Ok(observed) => {
                let check = compare::check_version(&entity, &observed, &expected);
                self.audit.temporal_checked += 1;
                if !check.ok {
                    self.audit.temporal_mismatch += 1;
                    self.fail(json!({
                        "op": "point_temporal",
                        "cut": cut.sequence,
                        "event_time": event_time,
                        "detail": check.detail
                    }));
                }
                Ok((
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: check.ok,
                        error: None,
                        detail: json!({
                            "cut_sequence": cut.sequence,
                            "event_time": event_time,
                            "check": check.detail
                        }),
                    },
                ))
            }
            Err(error) => Ok((
                service,
                failed(error.to_string(), json!({"entity": entity})),
            )),
        }
    }

    pub(super) fn do_range(&mut self, store: &Store, cycle: u64) -> Result<(u64, SlotOutcome)> {
        let Some(cut) = self.current_cut else {
            return Ok((0, missing_cut()));
        };
        let harness = Instant::now();
        let expected =
            self.model
                .expected_range(cut.sequence, self.range_cursor.as_deref(), RANGE_ROWS)?;
        self.harness_ns = self.harness_ns.saturating_add(elapsed_ns(harness));
        let limits = PageLimits {
            rows: RANGE_ROWS,
            ..PageLimits::default()
        };
        let started = Instant::now();
        let result = store.range(cut, self.range_cursor.as_deref(), limits);
        let service = elapsed_ns(started);
        match result {
            Ok(page) => {
                let check = compare::check_range(&page, &expected);
                self.audit.range_checked = self
                    .audit
                    .range_checked
                    .saturating_add(page.items.len() as u64);
                if !check.ok {
                    self.audit.range_mismatch += 1;
                    self.fail(json!({"op": "range_page", "cycle": cycle, "detail": check.detail}));
                }
                self.range_cursor = match page.next.clone() {
                    Some(next) => Some(next),
                    None => {
                        self.audit.range_restarts += 1;
                        None
                    }
                };
                Ok((
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: check.ok,
                        error: None,
                        detail: json!({"cut_sequence": cut.sequence, "check": check.detail}),
                    },
                ))
            }
            Err(error) => Ok((service, failed(error.to_string(), json!({"cycle": cycle})))),
        }
    }

    pub(super) fn do_feed(&mut self, store: &Store, _cycle: u64) -> Result<(u64, SlotOutcome)> {
        let Some(cut) = self.current_cut else {
            return Ok((0, missing_cut()));
        };
        let lag_before = cut.sequence.saturating_sub(self.feed_cursor);
        self.feed_lag.record(lag_before);
        let limits = PageLimits {
            rows: FEED_ROWS,
            ..PageLimits::default()
        };
        let started = Instant::now();
        let result = store.feed(cut, self.feed_cursor, limits);
        let service = elapsed_ns(started);
        match result {
            Ok(page) => {
                let identity_ok = page.cut == cut;
                if !identity_ok {
                    self.audit.identity_mismatch += 1;
                }
                let mut page_ok = identity_ok;
                for transaction in &page.items {
                    self.audit.feed_checked += 1;
                    let expected = self.model.expected_request(transaction.sequence)?;
                    let check = compare::check_transaction(transaction, &expected);
                    if !check.ok {
                        self.audit.feed_mismatch += 1;
                        page_ok = false;
                        self.fail(json!({
                            "op": "feed_catchup",
                            "sequence": transaction.sequence,
                            "detail": check.detail
                        }));
                    }
                }
                let next = match page.next {
                    Some(next) if next > self.feed_cursor => next,
                    _ => cut.sequence,
                };
                self.feed_cursor = next;
                let lag_after = cut.sequence.saturating_sub(next);
                self.audit.feed_catchups += 1;
                self.audit.feed_pages += 1;
                if lag_after == 0 {
                    self.audit.caught_up += 1;
                }
                Ok((
                    service,
                    SlotOutcome {
                        call_ok: true,
                        ok: page_ok,
                        error: None,
                        detail: json!({
                            "cut_sequence": cut.sequence,
                            "rows": page.items.len(),
                            "cursor_after": next,
                            "lag_before": lag_before,
                            "lag_after": lag_after,
                        }),
                    },
                ))
            }
            Err(error) => Ok((
                service,
                failed(error.to_string(), json!({"cursor": self.feed_cursor})),
            )),
        }
    }
}

fn failed(error: String, detail: Value) -> SlotOutcome {
    SlotOutcome {
        call_ok: false,
        ok: false,
        error: Some(error),
        detail,
    }
}

fn missing_cut() -> SlotOutcome {
    SlotOutcome {
        call_ok: false,
        ok: false,
        error: Some("no pinned cut is available".into()),
        detail: json!({}),
    }
}
