use crate::evidence::{Evidence, Metric, OutcomeAccounting};

use super::PromotionPolicy;

pub const VERIFIED_CASE_FRACTION: &str = "verified_case_fraction";

pub(super) fn holdout_metric(evidence: &Evidence, metric: &str) -> Option<Metric> {
    if metric != VERIFIED_CASE_FRACTION {
        return evidence.metric(metric).cloned();
    }
    if evidence.labels.is_empty() || !evidence.label_audit_issues().is_empty() {
        return None;
    }
    let mut accepted = 0;
    for case in &evidence.labels {
        match case.label.as_str() {
            "accepted" => accepted += 1,
            "rejected" => {}
            _ => return None,
        }
    }
    Some(Metric {
        value: f64::from(accepted) / evidence.labels.len() as f64,
        unit: "ratio".into(),
    })
}

pub(super) fn cost_within_policy(
    incumbent: &OutcomeAccounting,
    challenger: &OutcomeAccounting,
    policy: &PromotionPolicy,
) -> Option<bool> {
    let lhs = (challenger.cost_micro_usd as u128)
        .checked_mul(incumbent.independently_accepted as u128)?
        .checked_mul(1000)?;
    let rhs = (incumbent.cost_micro_usd as u128)
        .checked_mul(challenger.independently_accepted as u128)?
        .checked_mul(1000 + policy.max_cost_increase_permille as u128)?;
    Some(lhs <= rhs)
}
