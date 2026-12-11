//! Offline policy comparison on held-out, measured fixtures.
//!
//! Metrics use the real LZ4 measurement for every frame. An attempt is only
//! credited with savings when the measured result clears the product core's own
//! acceptance rule ([`crate::label::Measurement::worth_attempting`]); the core
//! still enforces its bounds, losslessness and floor during a real commit.

use serde::Serialize;

use crate::error::CalibrationError;
use crate::label::{self, Measurement};

/// Aggregate behaviour of one policy on a bounded fixture set.
#[derive(Debug, Clone, Serialize)]
pub struct PolicyMetrics {
    pub samples: usize,
    pub attempts: usize,
    pub attempt_rate: f32,
    pub worth_samples: usize,
    pub true_positive: usize,
    pub false_positive: usize,
    pub true_negative: usize,
    pub false_negative: usize,
    pub precision: Option<f32>,
    pub recall: Option<f32>,
    pub realized_savings_bytes: u64,
    pub realized_savings_ratio: f32,
    pub wasted_attempts: usize,
    pub total_plain_bytes: u64,
}

/// Model versus deterministic default rule on the same held-out frames.
#[derive(Debug, Clone, Serialize)]
pub struct RuleComparison {
    pub model: PolicyMetrics,
    pub default_size_rule: PolicyMetrics,
    pub model_minus_default_realized_bytes: i64,
    pub model_minus_default_attempts: i64,
}

/// Evaluate `policy` against bounded frames using real LZ4 measurements.
pub fn evaluate_policy(
    policy: &dyn qoredb::CompressionPolicy,
    frames: &[Vec<u8>],
) -> Result<PolicyMetrics, CalibrationError> {
    let mut metrics = PolicyMetrics {
        samples: 0,
        attempts: 0,
        attempt_rate: 0.0,
        worth_samples: 0,
        true_positive: 0,
        false_positive: 0,
        true_negative: 0,
        false_negative: 0,
        precision: None,
        recall: None,
        realized_savings_bytes: 0,
        realized_savings_ratio: 0.0,
        wasted_attempts: 0,
        total_plain_bytes: 0,
    };

    for frame in frames {
        let measurement = label::measure(frame)?;
        let worth = measurement.worth_attempting();
        let attempt = policy.try_compress(frame);
        metrics.samples += 1;
        metrics.total_plain_bytes += measurement.plain_len as u64;
        if worth {
            metrics.worth_samples += 1;
        }
        if attempt {
            metrics.attempts += 1;
        }
        match (attempt, worth) {
            (true, true) => {
                metrics.true_positive += 1;
                metrics.realized_savings_bytes += measurement.savings_bytes.max(0) as u64;
            }
            (true, false) => {
                metrics.false_positive += 1;
                metrics.wasted_attempts += 1;
            }
            (false, true) => metrics.false_negative += 1,
            (false, false) => metrics.true_negative += 1,
        }
    }

    metrics.attempt_rate = ratio(metrics.attempts, metrics.samples);
    metrics.precision = optional_ratio(metrics.true_positive, metrics.attempts);
    metrics.recall = optional_ratio(metrics.true_positive, metrics.worth_samples);
    metrics.realized_savings_ratio =
        ratio_u64(metrics.realized_savings_bytes, metrics.total_plain_bytes);
    Ok(metrics)
}

/// Compare the model to the deterministic default size rule.
pub fn compare_with_default(
    model: &crate::model::Model,
    frames: &[Vec<u8>],
) -> Result<RuleComparison, CalibrationError> {
    let model_metrics = evaluate_policy(model, frames)?;
    let default_metrics = evaluate_policy(&crate::model::DefaultSizeRule, frames)?;
    Ok(RuleComparison {
        model_minus_default_realized_bytes: model_metrics.realized_savings_bytes as i64
            - default_metrics.realized_savings_bytes as i64,
        model_minus_default_attempts: model_metrics.attempts as i64
            - default_metrics.attempts as i64,
        model: model_metrics,
        default_size_rule: default_metrics,
    })
}

/// Measure one frame exactly as the evaluation path does.
pub fn measure_frame(frame: &[u8]) -> Result<Measurement, CalibrationError> {
    Ok(label::measure(frame)?)
}

fn ratio(part: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        part as f32 / total as f32
    }
}

fn ratio_u64(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        part as f32 / total as f32
    }
}

fn optional_ratio(part: usize, total: usize) -> Option<f32> {
    (total > 0).then(|| part as f32 / total as f32)
}
