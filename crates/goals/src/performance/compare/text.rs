//! Human-readable failure text for failed gated checks.

use super::{MetricCheck, ModeRow, ScenarioRow};

pub(super) fn regression_line(
    scenario: &ScenarioRow,
    mode: &ModeRow,
    check: &MetricCheck,
) -> String {
    format!(
        "{} {} {}: {} -> {} {} ({} permille, tolerance {}%, {})",
        scenario.name,
        mode.mode.label(),
        check.metric.label(),
        median_text(check.baseline_median),
        median_text(check.candidate_median),
        check.unit,
        check
            .change_permille
            .map_or_else(|| "n/a".to_string(), |change| change.to_string()),
        check.tolerance_percent,
        if check.detail.is_empty() {
            "beyond tolerance"
        } else {
            check.detail.as_str()
        }
    )
}

fn median_text(value: Option<f64>) -> String {
    value.map_or_else(|| "missing".into(), |value| format!("{value:.3}"))
}
