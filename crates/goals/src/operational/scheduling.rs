use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use crate::GoalError;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub id: String,
    pub resource: String,
    pub start: i64,
    pub end: i64,
    pub weight: u64,
}

pub fn jobs(values: &[Value]) -> Result<Vec<Job>, GoalError> {
    let jobs: Vec<Job> = values
        .iter()
        .cloned()
        .map(|value| {
            serde_json::from_value(value)
                .map_err(|error| GoalError::Invalid(format!("job: {error}")))
        })
        .collect::<Result<_, _>>()?;
    validate(&jobs)?;
    Ok(jobs)
}

pub fn validate(jobs: &[Job]) -> Result<(), GoalError> {
    if jobs.len() > 20 {
        return Err(GoalError::Invalid(
            "the finite solver accepts at most 20 jobs".into(),
        ));
    }
    let mut ids = BTreeSet::new();
    for job in jobs {
        if !ids.insert(job.id.as_str()) {
            return Err(GoalError::Invalid(format!("duplicate job id {}", job.id)));
        }
        if job.start >= job.end {
            return Err(GoalError::Invalid(format!(
                "job {} has start >= end",
                job.id
            )));
        }
        if job.resource.trim().is_empty() {
            return Err(GoalError::Invalid(format!(
                "job {} has an empty resource",
                job.id
            )));
        }
    }
    Ok(())
}

/// Independent finite solver: maximum-weight conflict-free subset that covers
/// every required resource. Ties are not broken; any optimum is valid.
pub fn optimal_weight(jobs: &[Job], required: &[String]) -> Result<u64, GoalError> {
    validate(jobs)?;
    let n = jobs.len();
    if n >= 63 {
        return Err(GoalError::Invalid("job count too large".into()));
    }
    let mut best = None;
    for mask in 0u64..(1u64 << n) {
        if !feasible(jobs, required, mask) {
            continue;
        }
        let weight: u64 = (0..n)
            .filter(|index| mask & (1u64 << index) != 0)
            .map(|index| jobs[index].weight)
            .sum();
        best = Some(best.map_or(weight, |current: u64| current.max(weight)));
    }
    best.ok_or_else(|| GoalError::Invalid("no feasible subset exists".into()))
}

/// One optimal subset, for tests and advisory examples. Any optimum is valid.
pub fn best_subset(jobs: &[Job], required: &[String]) -> Result<Vec<String>, GoalError> {
    let optimum = optimal_weight(jobs, required)?;
    let n = jobs.len();
    for mask in 0u64..(1u64 << n) {
        if !feasible(jobs, required, mask) {
            continue;
        }
        let weight: u64 = (0..n)
            .filter(|index| mask & (1u64 << index) != 0)
            .map(|index| jobs[index].weight)
            .sum();
        if weight == optimum {
            return Ok(jobs
                .iter()
                .enumerate()
                .filter(|(index, _)| mask & (1u64 << index) != 0)
                .map(|(_, job)| job.id.clone())
                .collect());
        }
    }
    Err(GoalError::Invalid("no feasible subset exists".into()))
}

/// Verify a proposed subset and return its weight if it is feasible and covers
/// every required resource. Any subset with `optimal_weight` is accepted.
pub fn verify_subset(jobs: &[Job], required: &[String], ids: &[String]) -> Result<u64, String> {
    validate(jobs).map_err(|error| error.to_string())?;
    let by_id: std::collections::BTreeMap<&str, usize> = jobs
        .iter()
        .enumerate()
        .map(|(index, job)| (job.id.as_str(), index))
        .collect();
    let mut mask = 0u64;
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(format!("duplicate selected job {id}"));
        }
        let Some(index) = by_id.get(id.as_str()) else {
            return Err(format!("unknown selected job {id}"));
        };
        mask |= 1u64 << index;
    }
    if !feasible(jobs, required, mask) {
        return Err("selected jobs conflict or miss a required resource".into());
    }
    Ok((0..jobs.len())
        .filter(|index| mask & (1u64 << index) != 0)
        .map(|index| jobs[index].weight)
        .sum())
}

fn feasible(jobs: &[Job], required: &[String], mask: u64) -> bool {
    let mut by_resource: std::collections::BTreeMap<&str, Vec<&Job>> =
        std::collections::BTreeMap::new();
    for (index, job) in jobs.iter().enumerate() {
        if mask & (1u64 << index) != 0 {
            by_resource
                .entry(job.resource.as_str())
                .or_default()
                .push(job);
        }
    }
    for jobs in by_resource.values_mut() {
        jobs.sort_by_key(|job| (job.start, job.end));
        for pair in jobs.windows(2) {
            if pair[1].start < pair[0].end {
                return false;
            }
        }
    }
    required
        .iter()
        .all(|resource| by_resource.contains_key(resource.as_str()))
}
