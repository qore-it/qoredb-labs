//! Bounded latency samples and percentile summaries.

use serde_json::{Value, json};

pub const DEFAULT_SAMPLE_CAP: usize = 50_000;

pub struct Samples {
    values: Vec<u64>,
    cap: usize,
    dropped: u64,
    sum: u128,
}

impl Samples {
    pub fn new(cap: usize) -> Self {
        Self {
            values: Vec::new(),
            cap,
            dropped: 0,
            sum: 0,
        }
    }

    pub fn record(&mut self, value: u64) {
        self.sum += u128::from(value);
        if self.values.len() < self.cap {
            self.values.push(value);
        } else {
            self.dropped += 1;
        }
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn total(&self) -> u128 {
        self.sum
    }

    pub fn json(&self) -> Value {
        json!({
            "count": self.values.len(),
            "dropped_samples": self.dropped,
            "p50": percentile(&self.values, 0.50),
            "p90": percentile(&self.values, 0.90),
            "p99": percentile(&self.values, 0.99),
            "max": percentile(&self.values, 1.0),
            "total": self.sum.to_string(),
        })
    }
}

pub struct Latency {
    pub queued: Samples,
    pub service: Samples,
    pub completion: Samples,
    pub errors: u64,
}

impl Latency {
    pub fn new(cap: usize) -> Self {
        Self {
            queued: Samples::new(cap),
            service: Samples::new(cap),
            completion: Samples::new(cap),
            errors: 0,
        }
    }

    pub fn record(&mut self, queued: u64, service: u64) {
        self.queued.record(queued);
        self.service.record(service);
        self.completion.record(queued.saturating_add(service));
    }

    pub fn json(&self) -> Value {
        json!({
            "count": self.service.len(),
            "errors": self.errors,
            "queued": self.queued.json(),
            "service": self.service.json(),
            "completion": self.completion.json(),
        })
    }
}

pub fn percentile(values: &[u64], fraction: f64) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let index = ((sorted.len() as f64 - 1.0) * fraction).round() as usize;
    Some(sorted[index.min(sorted.len() - 1)])
}

pub fn combined_p99(groups: &[&Latency]) -> Option<u64> {
    let mut merged = Vec::new();
    for group in groups {
        merged.extend_from_slice(&group.completion.values);
    }
    percentile(&merged, 0.99)
}
