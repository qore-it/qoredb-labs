//! Client-side recording of raw per-operation telemetry and audit samples.

use std::time::Instant;

use serde_json::{Map, Value, json};

use super::{Client, Counts, WriteTiming};
use crate::audit_study::lane::Progress;
use crate::audit_study::stats::{Samples, p99};
use crate::audit_study::{SLOT_WRITE, class_name, duration_ns};

pub(super) struct OperationTrace<'a> {
    pub slot: usize,
    pub cycle: u64,
    pub offer: Instant,
    pub start: Instant,
    pub end: Instant,
    pub sample_at: Instant,
    pub outcome: &'static str,
    pub write: Option<WriteTiming>,
    pub progress: &'a Progress,
}

impl Client {
    pub fn begin_window(&mut self, epoch: Instant) {
        if self.window_epoch.is_none() {
            self.window_epoch = Some(epoch);
        }
        self.debt = Some(crate::audit_study::telemetry::DebtTelemetry::new(
            epoch,
            self.fixture.initial_transactions,
        ));
    }

    pub fn take_write_timing(&mut self) -> Option<WriteTiming> {
        self.write_timing.take()
    }

    pub fn sample_audit(&mut self, at: Instant, progress: &Progress) {
        let target = progress.target.map(|cut| cut.sequence);
        if let Some(debt) = self.debt.as_mut() {
            debt.sample(at, target, progress.audited_through);
        }
    }

    pub fn freeze_audit(&mut self, at: Instant, progress: &Progress) {
        let target = progress.target.map(|cut| cut.sequence);
        if let Some(debt) = self.debt.as_mut() {
            debt.freeze(at, target, progress.audited_through);
        }
    }

    pub(super) fn record_operation(&mut self, trace: OperationTrace<'_>) {
        let OperationTrace {
            slot,
            cycle,
            offer,
            start,
            end,
            sample_at,
            outcome,
            write,
            progress,
        } = trace;
        let Some(epoch) = self.window_epoch else {
            return;
        };
        let offered_ns = duration_ns(offer.saturating_duration_since(epoch));
        let start_ns = duration_ns(start.saturating_duration_since(epoch));
        let end_ns = duration_ns(end.saturating_duration_since(epoch));
        let sample_ns = duration_ns(sample_at.saturating_duration_since(epoch));
        let queue_ns = duration_ns(start.saturating_duration_since(offer));
        let product_ns = duration_ns(end.saturating_duration_since(start));
        let completion_ns = duration_ns(end.saturating_duration_since(offer));
        if start < offer
            || end < start
            || sample_at < end
            || self
                .last_offered_ns
                .is_some_and(|previous| offered_ns < previous)
            || self
                .last_product_end_ns
                .is_some_and(|previous| start_ns < previous)
        {
            self.stamps_ok = false;
        }
        if completion_ns != queue_ns.saturating_add(product_ns) {
            self.timing_coherent = false;
        }
        if self.first_offered_ns.is_none() {
            self.first_offered_ns = Some(offered_ns);
        }
        self.last_offered_ns = Some(offered_ns);
        self.last_product_end_ns = Some(end_ns);
        self.completion.record(completion_ns);
        self.class_completion[slot].record(completion_ns);
        {
            let counts = &mut self.counts[slot];
            counts.queue_ns = counts.queue_ns.saturating_add(queue_ns);
            counts.product_ns = counts.product_ns.saturating_add(product_ns);
            counts.completion_ns = counts.completion_ns.saturating_add(completion_ns);
            counts.completion_max_ns = counts.completion_max_ns.max(completion_ns);
        }
        let mut timing_present = false;
        let mut writer_ns = None;
        let mut durable_ns = None;
        if let Some(write) = write {
            timing_present = write.present();
            writer_ns = write.writer_acquire_ns;
            durable_ns = write.durable_commit_ns;
            if writer_ns
                .unwrap_or(0)
                .saturating_add(durable_ns.unwrap_or(0))
                > product_ns
            {
                self.timing_coherent = false;
            }
            let counts = &mut self.counts[slot];
            if let Some(value) = writer_ns {
                counts.writer_acquire_ns = counts.writer_acquire_ns.saturating_add(value);
            }
            if let Some(value) = durable_ns {
                counts.durable_commit_ns = counts.durable_commit_ns.saturating_add(value);
            }
            if timing_present {
                counts.timing_samples = counts.timing_samples.saturating_add(1);
            }
            if outcome == "ok" && !timing_present {
                counts.timing_missing = counts.timing_missing.saturating_add(1);
            }
        }
        if slot == SLOT_WRITE && outcome == "ok" && timing_present {
            self.write_timed = self.write_timed.saturating_add(1);
        }
        let write_value = if slot == SLOT_WRITE {
            json!({
                "sequence": write.and_then(|value| value.sequence),
                "writer_acquire_ns": writer_ns,
                "durable_commit_ns": durable_ns,
                "timing_present": timing_present,
                "ack_ns": if outcome == "ok" { Value::from(end_ns) } else { Value::Null },
            })
        } else {
            Value::Null
        };
        let row = json!({
            "cell": self.cell,
            "repeat": self.repeat,
            "op": class_name(slot),
            "cycle": cycle,
            "offered_ns": offered_ns,
            "product_start_ns": start_ns,
            "product_end_ns": end_ns,
            "completion_ns": completion_ns,
            "queue_ns": queue_ns,
            "product_ns": product_ns,
            "audit_sample_ns": sample_ns,
            "outcome": outcome,
            "audit": {
                "audited_through": progress.audited_through,
                "pages": progress.pages,
                "events": progress.events,
                "decoded_bytes": progress.decoded_bytes,
                "service_ns": progress.service_ns,
                "in_flight": progress.in_flight,
                "target": progress.target.map(|cut| cut.sequence),
            },
            "write": write_value,
        });
        self.raw_rows = self.raw_rows.saturating_add(1);
        self.evidence(row);
    }

    pub fn debt_json(&self) -> Value {
        match &self.debt {
            Some(debt) => debt.json(),
            None => json!({
                "oldest_unverified_age_ns": Value::Null,
                "oldest_unverified_sequence": Value::Null,
                "peak_sampled_oldest_ns": 0,
                "samples": 0,
                "max_sample_gap_ns": 0,
                "window_end_ns": 0,
            }),
        }
    }

    pub fn debt_valid(&self) -> bool {
        self.debt.as_ref().is_some_and(|debt| debt.valid())
    }

    pub fn debt_samples(&self) -> u64 {
        self.debt.as_ref().map_or(0, |debt| debt.samples())
    }

    pub fn write_timing_complete(&self) -> bool {
        self.counts[SLOT_WRITE].timing_missing == 0 && self.write_timed >= self.committed
    }

    pub fn raw_rows(&self) -> u64 {
        self.raw_rows
    }

    pub fn stamps_monotonic(&self) -> bool {
        self.stamps_ok
    }

    pub fn timing_coherent(&self) -> bool {
        self.timing_coherent
    }

    pub fn telemetry_json(&self) -> Value {
        let mut classes = Map::new();
        let mut total = Counts::default();
        for (slot, counts) in self.counts.iter().enumerate() {
            classes.insert(
                class_name(slot).to_string(),
                class_json(counts, &self.class_completion[slot]),
            );
            total.merge(counts);
        }
        classes.insert("total".into(), class_json(&total, &self.completion));
        let debt = match &self.debt {
            Some(debt) => debt,
            None => {
                return json!({
                    "classes": classes,
                    "raw": {
                        "rows": self.raw_rows,
                        "expected_rows": self.attempted_ops(),
                        "stamps_monotonic": self.stamps_ok,
                        "timing_coherent": self.timing_coherent,
                        "first_offered_ns": self.first_offered_ns,
                        "last_product_end_ns": self.last_product_end_ns,
                    },
                    "write_timing": {
                        "successful_writes": self.committed,
                        "successful_writes_timed": self.write_timed,
                        "timing_samples": self.counts[SLOT_WRITE].timing_samples,
                        "timing_missing": self.counts[SLOT_WRITE].timing_missing,
                        "complete": false,
                    },
                    "audit_sampling": Value::Null,
                });
            }
        };
        json!({
            "classes": classes,
            "raw": {
                "rows": self.raw_rows,
                "expected_rows": self.attempted_ops(),
                "stamps_monotonic": self.stamps_ok,
                "timing_coherent": self.timing_coherent,
                "first_offered_ns": self.first_offered_ns,
                "last_product_end_ns": self.last_product_end_ns,
            },
            "write_timing": {
                "successful_writes": self.committed,
                "successful_writes_timed": self.write_timed,
                "timing_samples": self.counts[SLOT_WRITE].timing_samples,
                "timing_missing": self.counts[SLOT_WRITE].timing_missing,
                "complete": self.write_timing_complete(),
            },
            "audit_sampling": {
                "samples": debt.samples(),
                "max_sample_gap_ns": debt.max_gap_ns(),
                "peak_sampled_oldest_ns": debt.peak_ns(),
                "first_sample_ns": debt.first_sample_ns(),
                "initial_frontier": debt.initial_frontier(),
                "last_sample_ns": debt.last_sample_ns(),
                "window_end_ns": debt.window_end_ns(),
                "oldest_unverified_sequence": debt.oldest_sequence(),
                "oldest_unverified_age_ns": debt.oldest_age_ns(),
                "valid": debt.valid(),
            },
        })
    }
}

fn class_json(counts: &Counts, completion: &Samples) -> Value {
    json!({
        "attempted": counts.attempted,
        "completed": counts.completed,
        "errors": counts.errors,
        "queue_ns_total": counts.queue_ns,
        "product_ns_total": counts.product_ns,
        "completion_ns_total": counts.completion_ns,
        "completion_ns_max": counts.completion_max_ns,
        "completion_p99_ns": p99(completion.values()),
        "writer_acquire_ns_total": counts.writer_acquire_ns,
        "durable_commit_ns_total": counts.durable_commit_ns,
        "timing_samples": counts.timing_samples,
        "timing_missing": counts.timing_missing,
    })
}
