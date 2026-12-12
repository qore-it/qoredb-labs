use std::collections::BTreeMap;

use serde::Serialize;

use crate::model::validate_token;
use crate::{Archive, ArchiveEntry, GoalError, TaskKey};

#[derive(Debug, PartialEq, Serialize)]
pub struct RetrievalAdvice {
    pub strategy: String,
    pub compared: u64,
    pub promoted: u64,
    pub utility: f64,
    pub recent_runs: Vec<String>,
}

pub fn retrieval_memory(
    archive: &Archive,
    task: &TaskKey,
    limit: usize,
) -> Result<Vec<RetrievalAdvice>, GoalError> {
    task.validate()?;
    if !(1..=50).contains(&limit) {
        return Err(GoalError::Invalid("memory limit must be in 1..=50".into()));
    }
    let mut scores = BTreeMap::<String, RetrievalAdvice>::new();
    for run in archive.entries()?.into_iter().rev() {
        let ArchiveEntry::Round(run) = run else {
            continue;
        };
        if run.task != *task
            || !run.incumbent_assessment.eligible_for_review()
            || !run.challenger_assessment.eligible_for_review()
            || run.comparison.violations.iter().any(|v| {
                !matches!(
                    v.code.as_str(),
                    "holdout_not_improved" | "cost_per_outcome_worse"
                )
            })
        {
            continue;
        }
        let change = run.nomination.change;
        let Some(strategy) = change.retrieval else {
            continue;
        };
        if change.architecture.is_some()
            || change.prompt.is_some()
            || !change.skills.is_empty()
            || change.ranking.is_some()
            || !change.weights.is_empty()
            || validate_token("retrieval strategy", &strategy).is_err()
        {
            continue;
        }
        let entry = scores.entry(strategy.clone()).or_insert(RetrievalAdvice {
            strategy,
            compared: 0,
            promoted: 0,
            utility: 0.5,
            recent_runs: Vec::new(),
        });
        entry.compared += 1;
        entry.promoted += u64::from(run.decision.promoted);
        if entry.recent_runs.len() < 4 {
            entry.recent_runs.push(run.run_id);
        }
    }
    let mut advice: Vec<_> = scores.into_values().collect();
    for strategy in &mut advice {
        strategy.utility = (strategy.promoted + 1) as f64 / (strategy.compared + 2) as f64;
    }
    advice.sort_by(|a, b| {
        b.utility
            .total_cmp(&a.utility)
            .then_with(|| b.compared.cmp(&a.compared))
            .then_with(|| a.strategy.cmp(&b.strategy))
    });
    advice.truncate(limit);
    Ok(advice)
}
