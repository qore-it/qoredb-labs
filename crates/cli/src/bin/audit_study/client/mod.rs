//! Time-scheduled foreground client plan: write, pinned point, bounded range
//! and durable feed page per cycle, measured against the offered wall clock.
//!
//! Each client operation has its own offered instant. Completion latency is
//! `product_call_end - offered_instant`, so inline audit work or worker
//! contention that delays a call is measured, never hidden by virtual time.
//! Verification runs after the product call and is excluded from latency; it
//! still delays later offers, which then show up as queueing.

mod checks;
mod drive;
mod report;
mod telemetry;

use std::time::Instant;

use qoredb::{CommitTiming, Cut, Page, PageLimits, Selector, Store, StoreId, Transaction};
use serde_json::{Value, json};

use super::evidence::Evidence;
use super::fixture::Fixture;
use super::lane::Lane;
use super::options::Options;
use super::stats::{DEFAULT_SAMPLE_CAP, Samples};
use super::telemetry::DebtTelemetry;
use super::{OPS_PER_CYCLE, Result, duration_ns};

pub const RANGE_ROWS: usize = 8;
pub const FEED_ROWS: usize = 32;
const MAX_FAILURES: usize = 32;

#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub attempted: u64,
    pub completed: u64,
    pub errors: u64,
    pub queue_ns: u64,
    pub product_ns: u64,
    pub completion_ns: u64,
    pub completion_max_ns: u64,
    pub writer_acquire_ns: u64,
    pub durable_commit_ns: u64,
    pub timing_samples: u64,
    pub timing_missing: u64,
}

/// Phase observations from one write attempt, bound to its receipt sequence.
#[derive(Clone, Copy, Default)]
pub struct WriteTiming {
    pub sequence: Option<u64>,
    pub writer_acquire_ns: Option<u64>,
    pub durable_commit_ns: Option<u64>,
}

impl WriteTiming {
    pub fn present(&self) -> bool {
        self.writer_acquire_ns.is_some() && self.durable_commit_ns.is_some()
    }
}

impl Counts {
    pub fn merge(&mut self, other: &Counts) {
        self.attempted = self.attempted.saturating_add(other.attempted);
        self.completed = self.completed.saturating_add(other.completed);
        self.errors = self.errors.saturating_add(other.errors);
        self.queue_ns = self.queue_ns.saturating_add(other.queue_ns);
        self.product_ns = self.product_ns.saturating_add(other.product_ns);
        self.completion_ns = self.completion_ns.saturating_add(other.completion_ns);
        self.completion_max_ns = self.completion_max_ns.max(other.completion_max_ns);
        self.writer_acquire_ns = self
            .writer_acquire_ns
            .saturating_add(other.writer_acquire_ns);
        self.durable_commit_ns = self
            .durable_commit_ns
            .saturating_add(other.durable_commit_ns);
        self.timing_samples = self.timing_samples.saturating_add(other.timing_samples);
        self.timing_missing = self.timing_missing.saturating_add(other.timing_missing);
    }
}

#[derive(Default)]
pub struct Verification {
    pub point_checked: u64,
    pub point_mismatch: u64,
    pub range_pages: u64,
    pub range_rows: u64,
    pub range_mismatch: u64,
    pub feed_pages: u64,
    pub feed_rows: u64,
    pub feed_mismatch: u64,
    pub identity_mismatch: u64,
    pub failures: Vec<Value>,
}

enum Step {
    Ok,
    Mismatch(Value),
    CallError(String),
    Fatal(String),
}

pub struct Client {
    options: Options,
    fixture: Fixture,
    cell: String,
    repeat: u32,
    store_id: StoreId,
    last_sequence: u64,
    latest: Vec<u64>,
    cut: Option<Cut>,
    feed_cursor: u64,
    range_cursor: Option<String>,
    counts: [Counts; OPS_PER_CYCLE as usize],
    verify: Verification,
    completion: Samples,
    class_completion: [Samples; OPS_PER_CYCLE as usize],
    committed: u64,
    committed_bytes: u64,
    acks: Vec<u64>,
    stop: Option<&'static str>,
    pub wall_hit: bool,
    evidence: Option<Evidence>,
    write_timing: Option<WriteTiming>,
    window_epoch: Option<Instant>,
    debt: Option<DebtTelemetry>,
    last_offered_ns: Option<u64>,
    first_offered_ns: Option<u64>,
    last_product_end_ns: Option<u64>,
    stamps_ok: bool,
    timing_coherent: bool,
    write_timed: u64,
    raw_rows: u64,
}

impl Client {
    pub fn new(
        options: Options,
        fixture: Fixture,
        cell: String,
        repeat: u32,
        store_id: StoreId,
        evidence: Option<Evidence>,
    ) -> Self {
        let mut latest = vec![0u64; fixture.entities];
        for sequence in 1..=fixture.initial_transactions {
            let index = ((sequence - 1) % fixture.entities as u64) as usize;
            latest[index] = sequence;
        }
        Self {
            last_sequence: fixture.initial_transactions,
            latest,
            fixture,
            options,
            cell,
            repeat,
            store_id,
            cut: None,
            feed_cursor: 0,
            range_cursor: None,
            counts: [Counts::default(); OPS_PER_CYCLE as usize],
            verify: Verification::default(),
            completion: Samples::new(DEFAULT_SAMPLE_CAP),
            class_completion: std::array::from_fn(|_| Samples::new(DEFAULT_SAMPLE_CAP)),
            committed: 0,
            committed_bytes: 0,
            acks: Vec::new(),
            stop: None,
            wall_hit: false,
            evidence,
            write_timing: None,
            window_epoch: None,
            debt: None,
            last_offered_ns: None,
            first_offered_ns: None,
            last_product_end_ns: None,
            stamps_ok: true,
            timing_coherent: true,
            write_timed: 0,
            raw_rows: 0,
        }
    }

    pub fn drive(
        &mut self,
        store: &mut Store,
        lane: &mut Lane,
        epoch: Instant,
        initial_cut: Cut,
    ) -> Result<()> {
        drive::run(self, store, lane, epoch, initial_cut)
    }

    fn write(
        &mut self,
        store: &mut Store,
        lane: &mut Lane,
        cycle: u64,
        started: &mut Instant,
    ) -> (Instant, Step) {
        let request = self.fixture.write_request(cycle);
        let expected_sequence = self.last_sequence.saturating_add(1);
        let payload_bytes = request.mutations[0].operation.payload().map_or(0, str::len);
        let mut timing = CommitTiming::default();
        *started = Instant::now();
        let result = store.commit_with_timing(&request, &mut timing);
        let end = Instant::now();
        self.write_timing = Some(WriteTiming {
            sequence: result.as_ref().ok().map(|receipt| receipt.sequence),
            writer_acquire_ns: timing.writer_acquire.map(duration_ns),
            durable_commit_ns: timing.durable_commit.map(duration_ns),
        });
        match result {
            Ok(receipt) => {
                if receipt.store_id != self.store_id
                    || receipt.sequence != expected_sequence
                    || receipt.events != 1
                {
                    return (
                        end,
                        Step::Mismatch(json!({
                            "ack_sequence": receipt.sequence,
                            "expected_sequence": expected_sequence,
                            "ack_events": receipt.events,
                            "store_match": receipt.store_id == self.store_id,
                        })),
                    );
                }
                self.last_sequence = receipt.sequence;
                self.committed = self.committed.saturating_add(1);
                self.committed_bytes = self.committed_bytes.saturating_add(payload_bytes as u64);
                self.acks.push(receipt.sequence);
                let index = (cycle % self.fixture.entities as u64) as usize;
                self.latest[index] = receipt.sequence;
                let cut = Cut {
                    store_id: self.store_id,
                    sequence: receipt.sequence,
                };
                self.cut = Some(cut);
                if let Some(debt) = self.debt.as_mut() {
                    debt.record_ack(receipt.sequence, end);
                }
                match lane.publish(cut) {
                    Ok(()) => (end, Step::Ok),
                    Err(error) => (end, Step::Fatal(error)),
                }
            }
            Err(error) => (end, Step::CallError(error.to_string())),
        }
    }

    fn point(&mut self, store: &Store, cycle: u64, started: &mut Instant) -> (Instant, Step) {
        let Some(cut) = self.cut else {
            return (Instant::now(), Step::CallError("no pinned cut".into()));
        };
        let index = (cycle % self.fixture.entities as u64) as usize;
        let entity = self.fixture.entity(index);
        let sequence = self.latest[index];
        let expected = match self.expected_payload(sequence) {
            Ok(payload) => payload,
            Err(error) => return (Instant::now(), Step::CallError(error)),
        };
        *started = Instant::now();
        let result = store.point(cut, &entity, Selector::Latest);
        let end = Instant::now();
        self.verify.point_checked += 1;
        match result {
            Ok(observed) => {
                match checks::version(&entity, cut, observed, sequence, &expected, &self.fixture) {
                    Some(detail) => {
                        self.verify.point_mismatch += 1;
                        (end, Step::Mismatch(detail))
                    }
                    None => (end, Step::Ok),
                }
            }
            Err(error) => (end, Step::CallError(error.to_string())),
        }
    }

    fn range(&mut self, store: &Store, cycle: u64, started: &mut Instant) -> (Instant, Step) {
        let Some(cut) = self.cut else {
            return (Instant::now(), Step::CallError("no pinned cut".into()));
        };
        let expected = self.expected_range(cut);
        let limits = PageLimits {
            rows: RANGE_ROWS,
            ..PageLimits::default()
        };
        *started = Instant::now();
        let result = store.range(cut, self.range_cursor.as_deref(), limits);
        let end = Instant::now();
        self.verify.range_pages += 1;
        match result {
            Ok(page) => {
                let detail = checks::range(&page, &expected, cut);
                self.verify.range_rows = self
                    .verify
                    .range_rows
                    .saturating_add(page.items.len() as u64);
                self.range_cursor = page.next.clone();
                if let Some(detail) = detail {
                    self.verify.range_mismatch += 1;
                    (
                        end,
                        Step::Mismatch(json!({"cycle": cycle, "detail": detail})),
                    )
                } else {
                    (end, Step::Ok)
                }
            }
            Err(error) => (end, Step::CallError(error.to_string())),
        }
    }

    fn feed(&mut self, store: &Store, cycle: u64, started: &mut Instant) -> (Instant, Step) {
        let Some(cut) = self.cut else {
            return (Instant::now(), Step::CallError("no pinned cut".into()));
        };
        let limits = PageLimits {
            rows: FEED_ROWS,
            ..PageLimits::default()
        };
        let after = self.feed_cursor;
        *started = Instant::now();
        let result = store.feed(cut, after, limits);
        let end = Instant::now();
        match result {
            Ok(page) => {
                let detail = self.check_feed(&page, cut);
                self.verify.feed_pages += 1;
                self.verify.feed_rows = self
                    .verify
                    .feed_rows
                    .saturating_add(page.items.len() as u64);
                let next = match page.next {
                    Some(next) if next > after => next,
                    _ => cut.sequence,
                };
                self.feed_cursor = next;
                match detail {
                    Some(detail) => {
                        self.verify.feed_mismatch += 1;
                        (
                            end,
                            Step::Mismatch(json!({"cycle": cycle, "detail": detail})),
                        )
                    }
                    None => (end, Step::Ok),
                }
            }
            Err(error) => (end, Step::CallError(error.to_string())),
        }
    }

    fn expected_payload(&self, sequence: u64) -> Result<String> {
        self.fixture
            .payload_for_sequence(sequence, self.fixture.cycle_for_sequence(sequence))
    }

    fn expected_range(&self, cut: Cut) -> Vec<(String, u64, String)> {
        let after = self.range_cursor.as_deref();
        let mut rows = Vec::new();
        for index in 0..self.fixture.entities {
            let entity = self.fixture.entity(index);
            if after.is_some_and(|cursor| entity.as_str() <= cursor) {
                continue;
            }
            let sequence = self.latest[index];
            if sequence == 0 || sequence > cut.sequence {
                continue;
            }
            if let Ok(payload) = self.expected_payload(sequence) {
                rows.push((entity, sequence, payload));
            }
        }
        rows
    }

    fn check_feed(&mut self, page: &Page<Transaction, u64>, cut: Cut) -> Option<Value> {
        let mut mismatches = Vec::new();
        if page.cut != cut {
            self.verify.identity_mismatch += 1;
            mismatches.push(json!("page cut differs"));
        }
        let after = self.feed_cursor;
        let end = page.next.unwrap_or(cut.sequence);
        if end <= after || end > cut.sequence {
            mismatches.push(json!({
                "reason": "invalid resume cursor",
                "after": after,
                "next": page.next,
                "cut": cut.sequence,
            }));
        }
        if end.saturating_sub(after) != page.items.len() as u64 {
            mismatches.push(json!({
                "reason": "page does not cover its cursor interval",
                "after": after,
                "end": end,
                "rows": page.items.len(),
            }));
        }
        if page.items.is_empty() && after < cut.sequence {
            mismatches.push(json!({
                "reason": "feed stalled below the cut",
                "after": after,
                "cut": cut.sequence,
            }));
        }
        let mut expected_sequence = after + 1;
        for transaction in &page.items {
            let expected = match self.fixture.request_for_sequence(transaction.sequence) {
                Ok(request) => request,
                Err(error) => {
                    mismatches.push(json!(error));
                    continue;
                }
            };
            if transaction.sequence != expected_sequence {
                mismatches.push(json!({
                    "sequence": transaction.sequence,
                    "expected_sequence": expected_sequence,
                }));
            }
            expected_sequence = transaction.sequence.saturating_add(1);
            if transaction.store_id != self.store_id {
                self.verify.identity_mismatch += 1;
                mismatches.push(json!({
                    "sequence": transaction.sequence,
                    "store_id": transaction.store_id.to_string(),
                }));
            }
            if transaction.request_id != expected.request_id {
                mismatches.push(json!({
                    "sequence": transaction.sequence,
                    "observed_request": transaction.request_id,
                    "expected_request": expected.request_id,
                }));
            }
            if transaction.events.len() != 1 {
                mismatches.push(json!({
                    "sequence": transaction.sequence,
                    "events": transaction.events.len(),
                }));
                continue;
            }
            let event = &transaction.events[0];
            let mutation = &expected.mutations[0];
            let payload = event.operation.payload().unwrap_or_default();
            let expected_payload = mutation.operation.payload().unwrap_or_default();
            if event.entity != mutation.entity
                || event.event_time != mutation.event_time
                || payload != expected_payload
            {
                mismatches.push(json!({
                    "sequence": transaction.sequence,
                    "entity": event.entity,
                    "expected_entity": mutation.entity,
                    "event_time": event.event_time,
                    "payload_bytes": payload.len(),
                    "expected_payload_bytes": expected_payload.len(),
                }));
            }
        }
        if mismatches.is_empty() {
            None
        } else {
            Some(json!(mismatches))
        }
    }

    fn fail(&mut self, value: Value) {
        if self.verify.failures.len() < MAX_FAILURES {
            self.verify.failures.push(value);
        }
    }

    fn evidence(&mut self, value: Value) {
        if let Some(evidence) = self.evidence.as_mut() {
            evidence.record(&value);
        }
    }
}
