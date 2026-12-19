//! Deterministic, advisory acquisition comparison under a fixed simulator budget.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::GoalError;

pub(super) const SCHEMA: &str = "qoredb-goals/convergence-acquisition/v1";
pub(super) const MAX_CANDIDATES: usize = 512;
pub(super) const MAX_BUDGET: usize = 64;
const FEATURE_DIMENSIONS: usize = 7;
const EXPLORATION_PERIOD: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Candidate {
    pub id: String,
    pub features: [u16; FEATURE_DIMENSIONS],
    pub survives: bool,
    pub blockers: u16,
}

pub(super) fn compare(items: &[Candidate], budget: usize) -> Result<Value, GoalError> {
    validate(items, budget)?;
    let total_survivors = items.iter().filter(|item| item.survives).count();
    let oracle_ceiling = budget.min(total_survivors);
    let mut canonical: Vec<&Candidate> = items.iter().collect();
    canonical.sort_by(|left, right| left.id.cmp(&right.id));

    let prefix_length = prefix_length(budget);
    if budget >= items.len() {
        return skipped(items.len(), budget, "no_inventory_headroom", oracle_ceiling);
    }
    if prefix_length >= budget {
        return skipped(items.len(), budget, "no_adaptation_budget", oracle_ceiling);
    }

    let baseline_choices = maximin_order(&canonical, budget);
    let baseline = summarize(&canonical, &baseline_choices);
    let baseline_survivors = baseline_choices
        .iter()
        .filter(|&&i| canonical[i].survives)
        .count();
    if baseline_survivors == oracle_ceiling {
        let mut out = skipped(items.len(), budget, "no_oracle_headroom", oracle_ceiling)?;
        out["baseline"] = baseline;
        return Ok(out);
    }
    let prefix = baseline_choices[..prefix_length].to_vec();
    let mut seen = BTreeSet::new();
    let mut learner_choices = Vec::with_capacity(budget);
    let mut positives = Vec::new();
    let mut negatives = Vec::new();
    for &index in &prefix {
        learner_choices.push(index);
        seen.insert(index);
        observe(&canonical, index, &mut positives, &mut negatives);
    }
    while learner_choices.len() < budget {
        let post_step = learner_choices.len() - prefix_length + 1;
        let explore = post_step.is_multiple_of(EXPLORATION_PERIOD)
            || positives.is_empty()
            || negatives.is_empty();
        let next = if explore {
            maximin_next(&canonical, &seen)
        } else {
            exploit_next(&canonical, &seen, &positives, &negatives)
        };
        let Some(index) = next else {
            break;
        };
        learner_choices.push(index);
        seen.insert(index);
        observe(&canonical, index, &mut positives, &mut negatives);
    }

    let learner = summarize(&canonical, &learner_choices);
    let learner_survivors = positives.len();
    let learner_minus_baseline = learner_survivors as i64 - baseline_survivors as i64;
    let ordering = learner_minus_baseline.cmp(&0);
    let outcome = match ordering {
        std::cmp::Ordering::Greater => "learner_ahead",
        std::cmp::Ordering::Less => "baseline_ahead",
        std::cmp::Ordering::Equal => "control_kept",
    };
    let recommendation = if ordering.is_gt() {
        "fresh_holdout_only"
    } else {
        "keep_baseline_control"
    };
    let prefix_ids: Vec<&str> = prefix
        .iter()
        .map(|&index| canonical[index].id.as_str())
        .collect();
    Ok(json!({
        "schema": SCHEMA,
        "mode": "simulated_replay_only",
        "advisory": true,
        "promotion": false,
        "heldout_claim": false,
        "safety_change": false,
        "candidate_count": items.len(),
        "budget": budget,
        "learned": true,
        "skip_reason": Value::Null,
        "shared_prefix": {"length": prefix_length, "ids": prefix_ids},
        "oracle_ceiling": oracle_ceiling,
        "baseline": baseline,
        "learner": learner,
        "comparison": {
            "learner_minus_baseline_survivors": learner_minus_baseline,
            "baseline_gap_to_oracle": oracle_ceiling - baseline_survivors,
            "learner_gap_to_oracle": oracle_ceiling - learner_survivors,
            "outcome": outcome,
            "recommendation": recommendation,
        },
        "diagnostics": [],
    }))
}

fn validate(items: &[Candidate], budget: usize) -> Result<(), GoalError> {
    if items.is_empty() {
        return Err(invalid("acquisition requires at least one candidate"));
    }
    if items.len() > MAX_CANDIDATES {
        return Err(invalid("acquisition accepts at most 512 candidates"));
    }
    if !(1..=MAX_BUDGET).contains(&budget) {
        return Err(invalid("acquisition budget must be in 1..=64"));
    }
    let mut ids = BTreeSet::new();
    let mut features = BTreeSet::new();
    for item in items {
        if item.id.trim().is_empty() {
            return Err(invalid("candidate id must be non-blank"));
        }
        if !ids.insert(item.id.as_str()) {
            return Err(invalid("duplicate candidate id"));
        }
        if !features.insert(item.features) {
            return Err(invalid("duplicate candidate features"));
        }
        if item.survives != (item.blockers == 0) {
            return Err(invalid("candidate survives flag must match blockers == 0"));
        }
    }
    Ok(())
}

fn skipped(
    candidate_count: usize,
    budget: usize,
    reason: &str,
    oracle_ceiling: usize,
) -> Result<Value, GoalError> {
    let mut diagnostics = vec![reason];
    if oracle_ceiling == 0 {
        diagnostics.push("no_true_survivors");
    }
    Ok(json!({
        "schema": SCHEMA,
        "mode": "simulated_replay_only",
        "advisory": true,
        "promotion": false,
        "heldout_claim": false,
        "safety_change": false,
        "candidate_count": candidate_count,
        "budget": budget,
        "learned": false,
        "skip_reason": reason,
        "shared_prefix": {"length": 0, "ids": []},
        "oracle_ceiling": oracle_ceiling,
        "baseline": empty_summary(),
        "learner": empty_summary(),
        "comparison": {
            "learner_minus_baseline_survivors": Value::Null,
            "baseline_gap_to_oracle": Value::Null,
            "learner_gap_to_oracle": Value::Null,
            "outcome": "skipped",
            "recommendation": "none",
        },
        "diagnostics": diagnostics,
    }))
}

fn empty_summary() -> Value {
    json!({
        "evaluations": 0,
        "chosen_ids": [],
        "distinct_survivors": 0,
        "first_hit": Value::Null,
        "failed_evaluations": 0,
        "blocker_diversity": 0,
        "blocker_values": [],
    })
}

fn summarize(canonical: &[&Candidate], choices: &[usize]) -> Value {
    let mut survivors = 0usize;
    let mut failed = 0usize;
    let mut first_hit = None;
    let mut blockers = BTreeSet::new();
    let mut ids = Vec::with_capacity(choices.len());
    for (step, &index) in choices.iter().enumerate() {
        let item = canonical[index];
        ids.push(item.id.as_str());
        if item.survives {
            survivors += 1;
            if first_hit.is_none() {
                first_hit = Some(step + 1);
            }
        } else {
            failed += 1;
            blockers.insert(item.blockers);
        }
    }
    json!({
        "evaluations": choices.len(),
        "chosen_ids": ids,
        "distinct_survivors": survivors,
        "first_hit": first_hit,
        "failed_evaluations": failed,
        "blocker_diversity": blockers.len(),
        "blocker_values": blockers.into_iter().collect::<Vec<_>>(),
    })
}

fn prefix_length(budget: usize) -> usize {
    (budget / 4).clamp(1, 8)
}

fn observe(
    canonical: &[&Candidate],
    index: usize,
    positives: &mut Vec<usize>,
    negatives: &mut Vec<usize>,
) {
    if canonical[index].survives {
        positives.push(index);
    } else {
        negatives.push(index);
    }
}

fn maximin_order(canonical: &[&Candidate], limit: usize) -> Vec<usize> {
    let mut seen = BTreeSet::new();
    let mut choices = Vec::with_capacity(limit);
    while choices.len() < limit {
        let Some(index) = maximin_next(canonical, &seen) else {
            break;
        };
        choices.push(index);
        seen.insert(index);
    }
    choices
}

fn maximin_next(canonical: &[&Candidate], seen: &BTreeSet<usize>) -> Option<usize> {
    let mut best: Option<(usize, (u8, usize))> = None;
    for (index, item) in canonical.iter().enumerate() {
        if seen.contains(&index) {
            continue;
        }
        let mut minimum = u8::MAX;
        let mut total = 0usize;
        for &other in seen {
            let dist = distance(&item.features, &canonical[other].features);
            minimum = minimum.min(dist);
            total += usize::from(dist);
        }
        if seen.is_empty() {
            minimum = FEATURE_DIMENSIONS as u8;
        }
        let key = (minimum, total);
        if match best {
            None => true,
            Some((_, best_key)) => key > best_key,
        } {
            best = Some((index, key));
        }
    }
    best.map(|(index, _)| index)
}

fn exploit_next(
    canonical: &[&Candidate],
    seen: &BTreeSet<usize>,
    positives: &[usize],
    negatives: &[usize],
) -> Option<usize> {
    let mut best: Option<(usize, (u8, u8, u8))> = None;
    for (index, item) in canonical.iter().enumerate() {
        if seen.contains(&index) {
            continue;
        }
        let d_pos = positives
            .iter()
            .map(|&other| distance(&item.features, &canonical[other].features))
            .min()?;
        let d_neg = negatives
            .iter()
            .map(|&other| distance(&item.features, &canonical[other].features))
            .min()
            .unwrap_or(u8::MAX);
        let novelty = seen
            .iter()
            .map(|&other| distance(&item.features, &canonical[other].features))
            .min()
            .unwrap_or(u8::MAX);
        let key = (d_pos, u8::MAX - d_neg, u8::MAX - novelty);
        if match best {
            None => true,
            Some((_, best_key)) => key < best_key,
        } {
            best = Some((index, key));
        }
    }
    best.map(|(index, _)| index)
}

fn distance(left: &[u16; FEATURE_DIMENSIONS], right: &[u16; FEATURE_DIMENSIONS]) -> u8 {
    left.iter()
        .zip(right.iter())
        .filter(|(a, b)| a != b)
        .count() as u8
}

fn invalid(message: &str) -> GoalError {
    GoalError::Invalid(message.to_string())
}

#[cfg(test)]
mod tests;
