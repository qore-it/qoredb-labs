//! Report-facing accessors and JSON summaries for the executor.

use serde_json::{Value, json};

use crate::mixed_study::evidence::EvidenceReport;
use crate::mixed_study::stats::{Latency, combined_p99};
use crate::mixed_study::{CLASS_COUNT, class_name};

impl super::Executor {
    pub fn counters_json(&self) -> Value {
        let mut classes = serde_json::Map::new();
        let mut totals = super::ClassCounts::default();
        let mut not_offered_total = 0u64;
        for slot in 0..CLASS_COUNT {
            let paced = self.counters[0][slot];
            let burst = self.counters[1][slot];
            let planned = paced.planned.saturating_add(burst.planned);
            let offered = paced.offered.saturating_add(burst.offered);
            let attempted = paced.attempted.saturating_add(burst.attempted);
            let completed = paced.completed.saturating_add(burst.completed);
            let errors = paced.errors.saturating_add(burst.errors);
            let refused = paced.refused.saturating_add(burst.refused);
            let abandoned = paced.abandoned.saturating_add(burst.abandoned);
            let missing = planned.saturating_sub(offered);
            not_offered_total = not_offered_total.saturating_add(missing);
            totals.planned = totals.planned.saturating_add(planned);
            totals.offered = totals.offered.saturating_add(offered);
            totals.attempted = totals.attempted.saturating_add(attempted);
            totals.completed = totals.completed.saturating_add(completed);
            totals.errors = totals.errors.saturating_add(errors);
            totals.refused = totals.refused.saturating_add(refused);
            totals.abandoned = totals.abandoned.saturating_add(abandoned);
            classes.insert(
                class_name(slot).to_string(),
                json!({
                    "planned": planned,
                    "offered": offered,
                    "attempted": attempted,
                    "completed": completed,
                    "errors": errors,
                    "refused_overflow": refused,
                    "abandoned_cap": abandoned,
                    "not_offered": missing,
                }),
            );
        }
        classes.insert(
            "total".into(),
            json!({
                "planned": totals.planned,
                "offered": totals.offered,
                "attempted": totals.attempted,
                "completed": totals.completed,
                "errors": totals.errors,
                "refused_overflow": totals.refused,
                "abandoned_cap": totals.abandoned,
                "not_offered": not_offered_total,
            }),
        );
        Value::Object(classes)
    }

    pub fn accounting_ok(&self) -> bool {
        (0..CLASS_COUNT).all(|slot| {
            (0..2).all(|segment| {
                let counts = self.counters[segment][slot];
                counts.offered == counts.attempted + counts.refused + counts.abandoned
                    && counts.attempted == counts.completed + counts.errors
            })
        })
    }

    pub fn stats_json(&self) -> Value {
        let segment_json = |segment: usize| -> Value {
            let mut classes = serde_json::Map::new();
            for (slot, latency) in self.stats[segment].iter().enumerate() {
                classes.insert(class_name(slot).to_string(), latency.json());
            }
            Value::Object(classes)
        };
        json!({
            "paced": segment_json(0),
            "burst": segment_json(1),
            "paced_backlog_peak_ops": self.backlog_peak[0],
            "burst_backlog_peak_ops": self.backlog_peak[1],
            "maintenance_paced": self.maintenance.service[0].json(),
            "maintenance_burst": self.maintenance.service[1].json(),
        })
    }

    pub fn audit_json(&self) -> Value {
        json!({
            "latest_checked": self.audit.latest_checked,
            "latest_mismatch": self.audit.latest_mismatch,
            "temporal_checked": self.audit.temporal_checked,
            "temporal_mismatch": self.audit.temporal_mismatch,
            "range_checked_rows": self.audit.range_checked,
            "range_mismatch": self.audit.range_mismatch,
            "range_restarts": self.audit.range_restarts,
            "feed_checked_rows": self.audit.feed_checked,
            "feed_mismatch": self.audit.feed_mismatch,
            "feed_pages": self.audit.feed_pages,
            "feed_catchups": self.audit.feed_catchups,
            "feed_caught_up": self.audit.caught_up,
            "feed_lag_before": self.feed_lag.json(),
            "identity_mismatch": self.audit.identity_mismatch,
            "failures": self.audit.failures,
            "failures_truncated": self.audit.latest_mismatch
                + self.audit.temporal_mismatch
                + self.audit.range_mismatch
                + self.audit.feed_mismatch
                > self.audit.failures.len() as u64,
        })
    }

    pub fn maintenance_json(&self) -> Value {
        json!({
            "enabled": self.maintenance_enabled,
            "ticks": self.maintenance.ticks,
            "pages": self.maintenance.pages,
            "transactions": self.maintenance.transactions,
            "events": self.maintenance.events,
            "passes": self.maintenance.passes,
            "cursor": self.maintenance.cursor,
            "target_head": self.maintenance.target.map(|cut| cut.sequence),
            "lag": self.maintenance.target.map(|cut| cut.sequence.saturating_sub(self.maintenance.cursor)),
            "lag_max": self.maintenance.lag_max,
            "errors": self.maintenance.errors,
            "note": "audit pages validate index and authority consistency; this is not a device scrub and runs no compaction",
        })
    }

    pub fn counters(&self) -> [[super::ClassCounts; CLASS_COUNT]; 2] {
        self.counters
    }

    pub fn maintenance(&self) -> &super::Maintenance {
        &self.maintenance
    }

    pub fn audit(&self) -> &super::ReadAudit {
        &self.audit
    }

    pub fn stats(&self) -> &[Vec<Latency>; 2] {
        &self.stats
    }

    pub fn committed(&self) -> (u64, u64) {
        (self.committed_writes, self.committed_bytes)
    }

    pub fn p99_paced_completion(&self) -> Option<u64> {
        let all: Vec<&Latency> = self.stats[0].iter().collect();
        combined_p99(&all)
    }

    pub fn harness_ns(&self) -> u64 {
        self.harness_ns
    }

    pub fn finish_evidence(&mut self) -> Option<EvidenceReport> {
        self.evidence.take().map(|evidence| {
            evidence.finish().unwrap_or_else(|error| EvidenceReport {
                path: String::new(),
                lines: 0,
                bytes: 0,
                capped: true,
                dropped: 0,
                error: Some(error),
            })
        })
    }
}
