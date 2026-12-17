//! Diagnostics only. Keep the declared comparison of medians as the gate.
use super::{MetricPlan, Mode, PairRow, Verdict, classify, median_odd};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Counts {
    pub regressed: usize,
    pub unchanged: usize,
    pub improved: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Diagnostics {
    pub min_delta: f64,
    pub median_delta: f64,
    pub max_delta: f64,
    pub baseline_first: Counts,
    pub candidate_first: Counts,
}

pub(super) fn analyze(mode: Mode, metric: &MetricPlan, pairs: &[PairRow]) -> Option<Diagnostics> {
    let mut baseline_first = Counts::default();
    let mut candidate_first = Counts::default();
    let mut deltas = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let counts = match (pair.baseline.order, pair.candidate.order) {
            (0, 1) => &mut baseline_first,
            (1, 0) => &mut candidate_first,
            _ => return None,
        };
        let baseline = pair.baseline.mode(mode)?.value(metric.id)?;
        let candidate = pair.candidate.mode(mode)?.value(metric.id)?;
        let delta = candidate - baseline;
        if !delta.is_finite() {
            return None;
        }
        match classify(metric, baseline, candidate).0 {
            Verdict::Regressed => counts.regressed += 1,
            Verdict::Unchanged => counts.unchanged += 1,
            Verdict::Improved => counts.improved += 1,
            Verdict::Missing => return None,
        }
        deltas.push(delta);
    }
    Some(Diagnostics {
        min_delta: deltas.iter().copied().reduce(f64::min)?,
        max_delta: deltas.iter().copied().reduce(f64::max)?,
        median_delta: median_odd(deltas)?,
        baseline_first,
        candidate_first,
    })
}
