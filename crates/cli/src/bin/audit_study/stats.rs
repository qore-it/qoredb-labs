//! Bounded latency samples and percentile summaries.

use serde_json::{Value, json};

pub const DEFAULT_SAMPLE_CAP: usize = 200_000;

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

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn values(&self) -> &[u64] {
        &self.values
    }

    #[cfg(test)]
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
            "total_ns": self.sum.to_string(),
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

pub fn p99(values: &[u64]) -> Option<u64> {
    percentile(values, 0.99)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_order_independent() {
        let mut values = vec![9, 1, 5, 3, 7];
        assert_eq!(percentile(&values, 0.5), Some(5));
        values.sort_unstable();
        assert_eq!(percentile(&values, 1.0), Some(9));
        assert_eq!(percentile(&[], 0.99), None);
    }

    #[test]
    fn samples_keep_the_sum_when_capped() {
        let mut samples = Samples::new(2);
        for value in [4, 5, 6] {
            samples.record(value);
        }
        assert_eq!(samples.len(), 2);
        assert_eq!(samples.total(), 15);
    }
}
