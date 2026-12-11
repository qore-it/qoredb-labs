//! Report-facing JSON summaries for the foreground client.

use serde_json::{Value, json};

use super::Counts;
use crate::audit_study::class_name;
use crate::audit_study::stats::p99;

impl super::Client {
    pub fn finish_evidence(&mut self) -> Option<crate::audit_study::evidence::EvidenceReport> {
        self.evidence.take().map(|evidence| evidence.finish())
    }

    pub fn stop(&self) -> Option<&'static str> {
        self.stop
    }

    pub fn completion_p99(&self) -> Option<u64> {
        p99(self.completion.values())
    }

    pub fn samples_dropped(&self) -> u64 {
        self.completion.dropped()
            + self
                .class_completion
                .iter()
                .map(crate::audit_study::stats::Samples::dropped)
                .sum::<u64>()
    }

    pub fn completed_ops(&self) -> u64 {
        self.counts.iter().map(|counts| counts.completed).sum()
    }

    pub fn error_count(&self) -> u64 {
        self.counts.iter().map(|counts| counts.errors).sum()
    }

    pub fn attempted_ops(&self) -> u64 {
        self.counts.iter().map(|counts| counts.attempted).sum()
    }

    pub fn committed(&self) -> u64 {
        self.committed
    }

    pub fn committed_bytes(&self) -> u64 {
        self.committed_bytes
    }

    pub fn acks(&self) -> &[u64] {
        &self.acks
    }

    pub fn p99_json(&self) -> Value {
        self.completion.json()
    }

    pub fn counters_json(&self) -> Value {
        let mut classes = serde_json::Map::new();
        let mut total = Counts::default();
        for (slot, counts) in self.counts.iter().enumerate() {
            classes.insert(
                class_name(slot).to_string(),
                json!({
                    "attempted": counts.attempted,
                    "completed": counts.completed,
                    "errors": counts.errors,
                    "service_ns": counts.product_ns.to_string(),
                }),
            );
            total.attempted += counts.attempted;
            total.completed += counts.completed;
            total.errors += counts.errors;
        }
        classes.insert(
            "total".into(),
            json!({
                "attempted": total.attempted,
                "completed": total.completed,
                "errors": total.errors,
                "planned": self.options.offered_ops(),
                "unserved": self.options.offered_ops().saturating_sub(total.attempted),
            }),
        );
        Value::Object(classes)
    }

    pub fn verification_json(&self) -> Value {
        json!({
            "point_checked": self.verify.point_checked,
            "point_mismatch": self.verify.point_mismatch,
            "range_pages": self.verify.range_pages,
            "range_rows": self.verify.range_rows,
            "range_mismatch": self.verify.range_mismatch,
            "feed_pages": self.verify.feed_pages,
            "feed_rows": self.verify.feed_rows,
            "feed_mismatch": self.verify.feed_mismatch,
            "identity_mismatch": self.verify.identity_mismatch,
            "failures": self.verify.failures,
        })
    }
}
