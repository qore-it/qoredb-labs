//! Single-owner virtual-queue executor for the mixed offered schedule.

mod reads;
mod report;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use qoredb::{Cut, PageLimits, Store, StoreId};
use serde_json::{Value, json};

use super::evidence::Evidence;
use super::model::Model;
use super::options::Options;
use super::stats::{DEFAULT_SAMPLE_CAP, Latency, Samples};
use super::{CLASS_COUNT, Result, class_name, elapsed_ns};

pub const RANGE_ROWS: usize = 8;
pub const FEED_ROWS: usize = 32;
pub const AUDIT_ROWS: usize = 32;
const MAX_FAILURES: usize = 32;

#[derive(Clone, Copy, Default)]
pub struct ClassCounts {
    pub planned: u64,
    pub offered: u64,
    pub attempted: u64,
    pub completed: u64,
    pub errors: u64,
    pub refused: u64,
    pub abandoned: u64,
}

#[derive(Default)]
pub struct ReadAudit {
    pub latest_checked: u64,
    pub latest_mismatch: u64,
    pub temporal_checked: u64,
    pub temporal_mismatch: u64,
    pub range_checked: u64,
    pub range_mismatch: u64,
    pub range_restarts: u64,
    pub feed_checked: u64,
    pub feed_mismatch: u64,
    pub feed_pages: u64,
    pub feed_catchups: u64,
    pub caught_up: u64,
    pub identity_mismatch: u64,
    pub failures: Vec<Value>,
}

pub struct Maintenance {
    pub target: Option<Cut>,
    pub cursor: u64,
    pub ticks: u64,
    pub pages: u64,
    pub transactions: u64,
    pub events: u64,
    pub passes: u64,
    pub lag_max: u64,
    pub errors: u64,
    pub service: [Latency; 2],
}

pub struct Executor {
    options: Options,
    cell: String,
    repeat: u32,
    maintenance_enabled: bool,
    model: Model,
    store_id: StoreId,
    current_cut: Option<Cut>,
    last_sequence: u64,
    committed_writes: u64,
    committed_bytes: u64,
    feed_cursor: u64,
    feed_lag: Samples,
    backlog_peak: [usize; 2],
    range_cursor: Option<String>,
    counters: [[ClassCounts; CLASS_COUNT]; 2],
    stats: [Vec<Latency>; 2],
    audit: ReadAudit,
    maintenance: Maintenance,
    stop: Option<&'static str>,
    pub wall_hit: bool,
    harness_ns: u64,
    evidence: Option<Evidence>,
}

pub(super) struct Queued {
    pub cycle: u64,
    pub slot: usize,
    pub segment: usize,
    pub offered_at: u64,
}

pub(super) struct SlotOutcome {
    pub call_ok: bool,
    pub ok: bool,
    pub error: Option<String>,
    pub detail: Value,
}

struct EventRecord {
    cycle: u64,
    slot: usize,
    segment: usize,
    offered_at: u64,
    queued: u64,
    service: u64,
}

impl Executor {
    pub fn new(
        options: Options,
        cell: String,
        repeat: u32,
        maintenance: bool,
        model: Model,
        store_id: StoreId,
        evidence: Option<Evidence>,
    ) -> Self {
        let segments = || -> Vec<Latency> {
            (0..CLASS_COUNT)
                .map(|_| Latency::new(DEFAULT_SAMPLE_CAP))
                .collect()
        };
        let initial_sequence = model.fixture().initial_batches;
        Self {
            options,
            cell,
            repeat,
            maintenance_enabled: maintenance,
            model,
            store_id,
            current_cut: None,
            last_sequence: initial_sequence,
            committed_writes: 0,
            committed_bytes: 0,
            feed_cursor: 0,
            feed_lag: Samples::new(DEFAULT_SAMPLE_CAP),
            backlog_peak: [0; 2],
            range_cursor: None,
            counters: [[ClassCounts::default(); CLASS_COUNT]; 2],
            stats: [segments(), segments()],
            audit: ReadAudit::default(),
            maintenance: Maintenance {
                target: None,
                cursor: 0,
                ticks: 0,
                pages: 0,
                transactions: 0,
                events: 0,
                passes: 0,
                lag_max: 0,
                errors: 0,
                service: [
                    Latency::new(DEFAULT_SAMPLE_CAP),
                    Latency::new(DEFAULT_SAMPLE_CAP),
                ],
            },
            stop: None,
            wall_hit: false,
            harness_ns: 0,
            evidence,
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn stop(&self) -> Option<&'static str> {
        self.stop
    }

    fn interval_ns(&self, cycle: u64) -> u64 {
        let micros = if cycle < self.options.paced_cycles {
            self.options.paced_interval_us
        } else {
            self.options.burst_interval_us
        };
        micros.saturating_mul(1_000)
    }

    fn segment(&self, cycle: u64) -> usize {
        usize::from(cycle >= self.options.paced_cycles)
    }

    pub fn drive(&mut self, store: &mut Store) -> Result<()> {
        let total_cycles = self.options.total_cycles();
        let started = Instant::now();
        let deadline = Duration::from_millis(self.options.max_wall_ms);
        let mut next_cycle = 0u64;
        let mut next_slot = 0usize;
        let mut next_at = 0u64;
        let mut model_now = 0u64;
        let mut queue: VecDeque<Queued> = VecDeque::new();
        let mut last_maintenance_cycle = None;
        loop {
            if self.stop.is_some() {
                break;
            }
            while next_cycle < total_cycles && next_at <= model_now {
                let segment = self.segment(next_cycle);
                let slot = next_slot;
                self.counters[segment][slot].offered += 1;
                if segment == 1 && queue.len() >= self.options.max_backlog {
                    self.counters[segment][slot].refused += 1;
                    self.evidence_event(
                        EventRecord {
                            cycle: next_cycle,
                            slot,
                            segment,
                            offered_at: next_at,
                            queued: 0,
                            service: 0,
                        },
                        "refused_overflow",
                        json!({"backlog": queue.len(), "cap": self.options.max_backlog}),
                    );
                } else {
                    queue.push_back(Queued {
                        cycle: next_cycle,
                        slot,
                        segment,
                        offered_at: next_at,
                    });
                    self.backlog_peak[segment] = self.backlog_peak[segment].max(queue.len());
                }
                let interval = self.interval_ns(next_cycle);
                next_slot += 1;
                if next_slot == CLASS_COUNT {
                    next_slot = 0;
                    next_cycle += 1;
                }
                next_at = next_at.saturating_add(interval);
            }
            if queue.is_empty() {
                if next_cycle >= total_cycles {
                    break;
                }
                model_now = model_now.max(next_at);
                continue;
            }
            if started.elapsed() >= deadline {
                self.wall_hit = true;
                self.stop = Some("wall_cap");
                break;
            }
            let op = queue.pop_front().expect("queue is not empty");
            let queued = model_now.saturating_sub(op.offered_at);
            let service = self.serve(store, &op, queued)?;
            model_now = model_now.saturating_add(service);
            if self.maintenance_enabled && last_maintenance_cycle != Some(op.cycle) {
                last_maintenance_cycle = Some(op.cycle);
                if started.elapsed() >= deadline {
                    self.wall_hit = true;
                    self.stop = Some("wall_cap");
                    break;
                }
                let service = self.maintenance_tick(store, op.segment);
                model_now = model_now.saturating_add(service);
            }
            if self.committed_bytes >= self.options.max_write_bytes {
                self.stop = Some("write_volume_cap");
                break;
            }
        }
        while let Some(op) = queue.pop_front() {
            self.counters[op.segment][op.slot].abandoned += 1;
            self.evidence_event(
                EventRecord {
                    cycle: op.cycle,
                    slot: op.slot,
                    segment: op.segment,
                    offered_at: op.offered_at,
                    queued: 0,
                    service: 0,
                },
                "abandoned_cap",
                json!({"reason": self.stop}),
            );
        }
        for (segment, cycles) in [
            (0usize, self.options.paced_cycles),
            (1usize, self.options.burst_cycles),
        ] {
            for counts in &mut self.counters[segment] {
                counts.planned = cycles;
            }
        }
        Ok(())
    }

    fn serve(&mut self, store: &mut Store, op: &Queued, queued: u64) -> Result<u64> {
        let (service, outcome) = self.serve_slot(store, op)?;
        let counts = &mut self.counters[op.segment][op.slot];
        counts.attempted += 1;
        if outcome.call_ok {
            counts.completed += 1;
        } else {
            counts.errors += 1;
            self.stats[op.segment][op.slot].errors += 1;
        }
        self.stats[op.segment][op.slot].record(queued, service);
        let label = if outcome.error.is_some() {
            "error"
        } else if outcome.ok {
            "ok"
        } else {
            "mismatch"
        };
        self.evidence_event(
            EventRecord {
                cycle: op.cycle,
                slot: op.slot,
                segment: op.segment,
                offered_at: op.offered_at,
                queued,
                service,
            },
            label,
            json!({
                "call_ok": outcome.call_ok,
                "verification_ok": outcome.ok,
                "error": outcome.error,
                "detail": outcome.detail,
            }),
        );
        if !outcome.call_ok && self.stop.is_none() {
            self.stop = Some("operation_error");
        }
        Ok(service)
    }

    fn serve_slot(&mut self, store: &mut Store, op: &Queued) -> Result<(u64, SlotOutcome)> {
        match op.slot {
            super::SLOT_PIN => Ok(self.do_pin(store)),
            super::SLOT_WRITE => self.do_write(store, op.cycle),
            super::SLOT_LATEST => self.do_latest(store, op.cycle),
            super::SLOT_TEMPORAL => self.do_temporal(store, op.cycle),
            super::SLOT_RANGE => self.do_range(store, op.cycle),
            super::SLOT_FEED => self.do_feed(store, op.cycle),
            _ => unreachable!("every plan slot is known"),
        }
    }

    fn maintenance_tick(&mut self, store: &mut Store, segment: usize) -> u64 {
        self.maintenance.ticks += 1;
        let mut service = 0u64;
        if self.maintenance.target.is_none() {
            let started = Instant::now();
            let result = store.pin(None);
            let pin_service = elapsed_ns(started);
            service = service.saturating_add(pin_service);
            match result {
                Ok(cut) => {
                    if cut.store_id != self.store_id {
                        self.audit.identity_mismatch += 1;
                    }
                    self.maintenance.target = Some(cut);
                }
                Err(_) => {
                    self.maintenance.errors += 1;
                    if self.stop.is_none() {
                        self.stop = Some("operation_error");
                    }
                    return service;
                }
            }
        }
        let Some(target) = self.maintenance.target else {
            return service;
        };
        if self.maintenance.cursor >= target.sequence {
            self.maintenance.target = None;
            return service;
        }
        let limits = PageLimits {
            rows: AUDIT_ROWS,
            ..PageLimits::default()
        };
        let started = Instant::now();
        let result = store.audit_page(target, self.maintenance.cursor, limits);
        let page_service = elapsed_ns(started);
        service = service.saturating_add(page_service);
        match result {
            Ok(page) => {
                self.maintenance.pages += 1;
                self.maintenance.transactions += page.transactions as u64;
                self.maintenance.events += page.events as u64;
                self.maintenance.cursor = page.next.unwrap_or(target.sequence);
                let lag = target.sequence.saturating_sub(self.maintenance.cursor);
                self.maintenance.lag_max = self.maintenance.lag_max.max(lag);
                if self.maintenance.cursor >= target.sequence {
                    self.maintenance.passes += 1;
                    self.maintenance.target = None;
                }
            }
            Err(_) => {
                self.maintenance.errors += 1;
                if self.stop.is_none() {
                    self.stop = Some("operation_error");
                }
            }
        }
        self.maintenance.service[segment].record(0, service);
        service
    }

    fn evidence_event(&mut self, event: EventRecord, outcome: &str, detail: Value) {
        let Some(evidence) = self.evidence.as_mut() else {
            return;
        };
        evidence.record(&json!({
            "cell": self.cell,
            "repeat": self.repeat,
            "cycle": event.cycle,
            "op": class_name(event.slot),
            "segment": if event.segment == 0 { "paced" } else { "burst" },
            "offered_at_ns": event.offered_at,
            "queued_ns": event.queued,
            "service_ns": event.service,
            "completion_ns": event.queued.saturating_add(event.service),
            "outcome": outcome,
            "detail": detail,
        }));
    }

    pub(super) fn fail(&mut self, value: Value) {
        if self.audit.failures.len() < MAX_FAILURES {
            self.audit.failures.push(value);
        }
    }
}
