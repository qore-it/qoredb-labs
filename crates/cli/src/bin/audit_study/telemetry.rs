//! Bounded audit-debt telemetry sampled on foreground operation boundaries.
//!
//! Samples are taken just after initial publication, after each handled
//! operation and at the frozen window end. The peak is not
//! a continuous maximum and never a claim about work that was not sampled.
//!
//! A seed row (`sequence <= initial_transactions`) was acknowledged before the
//! window started, so its ACK origin is the window epoch; its measured age is
//! therefore a lower bound on the true age. A window row uses the recorded
//! instant of its own verified ACK. If that origin cannot be established the
//! geometry is invalid and the caller must refuse eligibility rather than
//! invent a zero.

use std::time::Instant;

use serde::Serialize;
use serde_json::{Value, json};

use super::duration_ns;

struct FrozenDebt {
    oldest_age_ns: Option<u64>,
    oldest_sequence: Option<u64>,
    window_end_ns: u64,
}

#[derive(Clone, Copy, Serialize)]
pub struct AuditFrontier {
    target: Option<u64>,
    audited_through: u64,
}

/// Monotonic-clock debt samples with a frozen snapshot for the gate.
pub struct DebtTelemetry {
    epoch: Instant,
    initial_transactions: u64,
    ack: Vec<Option<Instant>>,
    samples: u64,
    peak_ns: u64,
    max_gap_ns: u64,
    first_sample_ns: Option<u64>,
    initial_frontier: Option<AuditFrontier>,
    last_sample: Option<Instant>,
    geometry_ok: bool,
    frozen: Option<FrozenDebt>,
}

impl DebtTelemetry {
    pub fn new(epoch: Instant, initial_transactions: u64) -> Self {
        Self {
            epoch,
            initial_transactions,
            ack: Vec::new(),
            samples: 0,
            peak_ns: 0,
            max_gap_ns: 0,
            first_sample_ns: None,
            initial_frontier: None,
            last_sample: None,
            geometry_ok: true,
            frozen: None,
        }
    }

    /// Records the instant a verified window ACK was returned. Replays and
    /// refusals never publish, so they have no call here.
    pub fn record_ack(&mut self, sequence: u64, at: Instant) {
        let Some(index) = self.window_index(sequence) else {
            return;
        };
        if self.ack.len() <= index {
            self.ack.resize(index + 1, None);
        }
        self.ack[index] = Some(at);
    }

    /// Samples `(target, audited_through)` at an operation boundary.
    pub fn sample(&mut self, at: Instant, target: Option<u64>, audited_through: u64) {
        if self.samples == 0 {
            self.initial_frontier = Some(AuditFrontier {
                target,
                audited_through,
            });
        }
        self.observe(at);
        self.accumulate(at, target, audited_through);
    }

    /// Freezes the exact end-of-window age and records that instant as the last
    /// sample. A positive debt with no valid origin leaves both fields null and
    /// the geometry invalid; it is never rewritten as zero debt.
    pub fn freeze(&mut self, at: Instant, target: Option<u64>, audited_through: u64) {
        self.observe(at);
        self.accumulate(at, target, audited_through);
        let window_end_ns = self.relative_ns(at);
        let (oldest_age_ns, oldest_sequence) = self.end_debt(at, target, audited_through);
        self.frozen = Some(FrozenDebt {
            oldest_age_ns,
            oldest_sequence,
            window_end_ns,
        });
    }

    pub fn valid(&self) -> bool {
        let Some(frozen) = &self.frozen else {
            return false;
        };
        if !self.geometry_ok || self.samples == 0 || self.first_sample_ns.is_none() {
            return false;
        }
        if self.max_gap_ns > frozen.window_end_ns || self.peak_ns > frozen.window_end_ns {
            return false;
        }
        match (frozen.oldest_age_ns, frozen.oldest_sequence) {
            (Some(age), Some(_)) => age <= self.peak_ns,
            (None, None) => true,
            _ => false,
        }
    }

    pub fn samples(&self) -> u64 {
        self.samples
    }

    pub fn peak_ns(&self) -> u64 {
        self.peak_ns
    }

    pub fn max_gap_ns(&self) -> u64 {
        self.max_gap_ns
    }

    pub fn window_end_ns(&self) -> Option<u64> {
        self.frozen.as_ref().map(|frozen| frozen.window_end_ns)
    }

    pub fn oldest_sequence(&self) -> Option<u64> {
        self.frozen
            .as_ref()
            .and_then(|frozen| frozen.oldest_sequence)
    }

    pub fn oldest_age_ns(&self) -> Option<u64> {
        self.frozen.as_ref().and_then(|frozen| frozen.oldest_age_ns)
    }

    pub fn first_sample_ns(&self) -> Option<u64> {
        self.first_sample_ns
    }

    pub fn initial_frontier(&self) -> Option<AuditFrontier> {
        self.initial_frontier
    }

    pub fn last_sample_ns(&self) -> Option<u64> {
        self.last_sample.map(|last| self.relative_ns(last))
    }

    /// The gate-facing `audit.debt_age` object.
    pub fn json(&self) -> Value {
        let (age, sequence, window_end_ns) = match &self.frozen {
            Some(frozen) => (
                frozen.oldest_age_ns,
                frozen.oldest_sequence,
                frozen.window_end_ns,
            ),
            None => (None, None, 0),
        };
        json!({
            "oldest_unverified_age_ns": age,
            "oldest_unverified_sequence": sequence,
            "peak_sampled_oldest_ns": self.peak_ns,
            "samples": self.samples,
            "max_sample_gap_ns": self.max_gap_ns,
            "window_end_ns": window_end_ns,
        })
    }

    fn observe(&mut self, at: Instant) {
        if at < self.epoch {
            self.geometry_ok = false;
        }
        let relative = self.relative_ns(at);
        if let Some(last) = self.last_sample {
            if at < last {
                self.geometry_ok = false;
            }
            let gap = duration_ns(at.saturating_duration_since(last));
            self.max_gap_ns = self.max_gap_ns.max(gap);
        }
        self.last_sample = Some(at);
        self.samples = self.samples.saturating_add(1);
        self.first_sample_ns.get_or_insert(relative);
    }

    fn accumulate(&mut self, at: Instant, target: Option<u64>, audited_through: u64) {
        let Some(target) = target else {
            return;
        };
        if target < audited_through {
            self.geometry_ok = false;
            return;
        }
        if target == audited_through {
            return;
        }
        let Some(oldest) = audited_through.checked_add(1) else {
            self.geometry_ok = false;
            return;
        };
        let Some(origin) = self.origin(oldest) else {
            self.geometry_ok = false;
            return;
        };
        if at < origin {
            self.geometry_ok = false;
            return;
        }
        let age = duration_ns(at.saturating_duration_since(origin));
        self.peak_ns = self.peak_ns.max(age);
    }

    fn end_debt(
        &mut self,
        at: Instant,
        target: Option<u64>,
        audited_through: u64,
    ) -> (Option<u64>, Option<u64>) {
        let Some(target) = target else {
            return (None, None);
        };
        if target <= audited_through {
            return (None, None);
        }
        let oldest = match audited_through.checked_add(1) {
            Some(oldest) => oldest,
            None => {
                self.geometry_ok = false;
                return (None, None);
            }
        };
        let age = match self.origin(oldest) {
            Some(origin) if at >= origin => Some(duration_ns(at.saturating_duration_since(origin))),
            _ => {
                self.geometry_ok = false;
                None
            }
        };
        (age, Some(oldest))
    }

    fn origin(&self, sequence: u64) -> Option<Instant> {
        if sequence <= self.initial_transactions {
            return Some(self.epoch);
        }
        let index = self.window_index(sequence)?;
        self.ack.get(index).copied().flatten()
    }

    fn window_index(&self, sequence: u64) -> Option<usize> {
        let delta = sequence
            .checked_sub(self.initial_transactions)?
            .checked_sub(1)?;
        usize::try_from(delta).ok()
    }

    fn relative_ns(&self, at: Instant) -> u64 {
        duration_ns(at.saturating_duration_since(self.epoch))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn at(base: Instant, nanos: u64) -> Instant {
        base + Duration::from_nanos(nanos)
    }

    #[test]
    fn seed_rows_use_the_window_epoch_as_origin() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.sample(at(base, 0), Some(4), 0);
        debt.sample(at(base, 10), Some(4), 2);
        debt.freeze(at(base, 12), Some(4), 3);
        let value = debt.json();
        assert_eq!(value["oldest_unverified_sequence"], 4);
        assert_eq!(value["oldest_unverified_age_ns"], 12);
        assert_eq!(value["peak_sampled_oldest_ns"], 12);
        assert_eq!(value["samples"], 3);
        assert_eq!(value["max_sample_gap_ns"], 10);
        assert_eq!(value["window_end_ns"], 12);
        assert!(debt.valid(), "{value}");
    }

    #[test]
    fn window_rows_use_their_recorded_ack_instant() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.record_ack(5, at(base, 100));
        debt.record_ack(6, at(base, 200));
        debt.sample(at(base, 300), Some(6), 4);
        debt.freeze(at(base, 400), Some(6), 4);
        let value = debt.json();
        assert_eq!(value["oldest_unverified_sequence"], 5);
        assert_eq!(value["oldest_unverified_age_ns"], 300);
        assert_eq!(value["peak_sampled_oldest_ns"], 300);
        assert!(debt.valid(), "{value}");
    }

    #[test]
    fn zero_end_debt_yields_null_age_and_sequence() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.sample(at(base, 10), Some(6), 2);
        debt.freeze(at(base, 60), Some(6), 6);
        let value = debt.json();
        assert_eq!(value["oldest_unverified_age_ns"], Value::Null);
        assert_eq!(value["oldest_unverified_sequence"], Value::Null);
        assert_eq!(value["peak_sampled_oldest_ns"], 10);
        assert_eq!(value["samples"], 2);
        assert!(debt.valid(), "{value}");
    }

    #[test]
    fn positive_debt_without_an_origin_is_invalid_not_zero() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.freeze(at(base, 20), Some(6), 4);
        let value = debt.json();
        assert_eq!(value["oldest_unverified_age_ns"], Value::Null);
        assert_eq!(value["oldest_unverified_sequence"], 5);
        assert!(!debt.valid(), "{value}");
    }

    #[test]
    fn malformed_progress_is_invalid() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.sample(at(base, 10), Some(3), 5);
        debt.freeze(at(base, 20), Some(3), 5);
        assert!(!debt.valid());
    }

    #[test]
    fn duplicate_samples_count_with_a_zero_gap() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        let instant = at(base, 5);
        debt.sample(instant, Some(4), 0);
        debt.sample(instant, Some(4), 0);
        debt.freeze(at(base, 30), Some(4), 4);
        let value = debt.json();
        assert_eq!(value["samples"], 3);
        assert_eq!(value["max_sample_gap_ns"], 25);
        assert!(debt.valid(), "{value}");
    }

    #[test]
    fn peak_is_sampled_not_continuous_and_gap_is_the_largest_spacing() {
        let base = Instant::now();
        let mut debt = DebtTelemetry::new(base, 4);
        debt.sample(at(base, 5), Some(4), 0);
        debt.sample(at(base, 20), Some(4), 0);
        debt.freeze(at(base, 21), Some(4), 4);
        let value = debt.json();
        assert_eq!(value["peak_sampled_oldest_ns"], 20);
        assert_eq!(value["max_sample_gap_ns"], 15);
        assert_eq!(value["samples"], 3);
        assert_eq!(value["oldest_unverified_age_ns"], Value::Null);
        assert!(debt.valid(), "{value}");
    }
}
