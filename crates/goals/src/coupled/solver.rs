use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::GoalError;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub id: String,
    pub resources: Vec<String>,
    pub start: i64,
    pub end: i64,
    pub weight: u64,
    pub crew: i64,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub exclusive_group: Option<String>,
}

pub fn jobs(values: &[serde_json::Value]) -> Result<Vec<Job>, GoalError> {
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
    if jobs.is_empty() || jobs.len() > 18 {
        return Err(GoalError::Invalid(
            "the exact solver accepts 1..=18 jobs".into(),
        ));
    }
    let mut ids = BTreeSet::new();
    for job in jobs {
        if !ids.insert(job.id.as_str()) {
            return Err(GoalError::Invalid(format!("duplicate job id {}", job.id)));
        }
        if job.resources.is_empty() {
            return Err(GoalError::Invalid(format!(
                "job {} has no resources",
                job.id
            )));
        }
        let mut resources = BTreeSet::new();
        for resource in &job.resources {
            if resource.trim().is_empty() || !resources.insert(resource.as_str()) {
                return Err(GoalError::Invalid(format!(
                    "job {} has an empty or duplicate resource",
                    job.id
                )));
            }
        }
        if job.start >= job.end || job.crew <= 0 {
            return Err(GoalError::Invalid(format!(
                "job {} has an invalid window or crew",
                job.id
            )));
        }
        if job
            .exclusive_group
            .as_deref()
            .is_some_and(|group| group.trim().is_empty())
        {
            return Err(GoalError::Invalid(format!(
                "job {} has an empty exclusive group",
                job.id
            )));
        }
    }
    for job in jobs {
        for required in &job.requires {
            if required == &job.id || !ids.contains(required.as_str()) {
                return Err(GoalError::Invalid(format!(
                    "job {} requires an unknown or self job",
                    job.id
                )));
            }
        }
    }
    detect_cycle(jobs)
}

fn detect_cycle(jobs: &[Job]) -> Result<(), GoalError> {
    let by_id: BTreeMap<&str, &Job> = jobs.iter().map(|job| (job.id.as_str(), job)).collect();
    let mut visiting = BTreeSet::new();
    let mut done = BTreeSet::new();
    for job in jobs {
        visit(job.id.as_str(), &by_id, &mut visiting, &mut done)?;
    }
    Ok(())
}

fn visit<'a>(
    id: &'a str,
    by_id: &BTreeMap<&'a str, &'a Job>,
    visiting: &mut BTreeSet<&'a str>,
    done: &mut BTreeSet<&'a str>,
) -> Result<(), GoalError> {
    if done.contains(id) {
        return Ok(());
    }
    if !visiting.insert(id) {
        return Err(GoalError::Invalid(format!("prerequisite cycle at {id}")));
    }
    let job = by_id
        .get(id)
        .ok_or_else(|| GoalError::Invalid(format!("unknown job {id}")))?;
    for required in &job.requires {
        visit(required.as_str(), by_id, visiting, done)?;
    }
    visiting.remove(id);
    done.insert(id);
    Ok(())
}

/// Exact optimum over all 2^n subsets: shared crew per minute, resource
/// conflicts, prerequisites, exclusive groups and required-resource coverage.
pub fn optimal_weight(jobs: &[Job], capacity: i64, required: &[String]) -> Result<u64, GoalError> {
    validate(jobs)?;
    if capacity <= 0 {
        return Err(GoalError::Invalid("crew capacity must be positive".into()));
    }
    let n = jobs.len();
    let mut best = None;
    for mask in 0u64..(1u64 << n) {
        if !feasible(jobs, capacity, required, mask)? {
            continue;
        }
        let weight = weight(jobs, mask)?;
        best = Some(best.map_or(weight, |current: u64| current.max(weight)));
    }
    best.ok_or_else(|| GoalError::Invalid("no feasible subset exists".into()))
}

pub fn best_subset(
    jobs: &[Job],
    capacity: i64,
    required: &[String],
) -> Result<Vec<String>, GoalError> {
    let optimum = optimal_weight(jobs, capacity, required)?;
    let n = jobs.len();
    for mask in 0u64..(1u64 << n) {
        if feasible(jobs, capacity, required, mask)? && weight(jobs, mask)? == optimum {
            return Ok(selected_ids(jobs, mask));
        }
    }
    Err(GoalError::Invalid("no feasible subset exists".into()))
}

pub fn verify_subset(
    jobs: &[Job],
    capacity: i64,
    required: &[String],
    ids: &[String],
) -> Result<u64, String> {
    validate(jobs).map_err(|error| error.to_string())?;
    if capacity <= 0 {
        return Err("crew capacity must be positive".into());
    }
    let by_id: BTreeMap<&str, usize> = jobs
        .iter()
        .enumerate()
        .map(|(index, job)| (job.id.as_str(), index))
        .collect();
    let mut seen = BTreeSet::new();
    let mut mask = 0u64;
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(format!("duplicate selected job {id}"));
        }
        let Some(index) = by_id.get(id.as_str()) else {
            return Err(format!("unknown selected job {id}"));
        };
        mask |= 1u64 << index;
    }
    if !feasible(jobs, capacity, required, mask).map_err(|error| error.to_string())? {
        return Err("selected jobs violate a coupled constraint".into());
    }
    weight(jobs, mask).map_err(|error| error.to_string())
}

fn feasible(
    jobs: &[Job],
    capacity: i64,
    required: &[String],
    mask: u64,
) -> Result<bool, GoalError> {
    let mut selected = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        if mask & (1u64 << index) != 0 {
            selected.push(job);
        }
    }
    let selected_ids: BTreeSet<&str> = selected.iter().map(|job| job.id.as_str()).collect();
    for job in &selected {
        for prerequisite in &job.requires {
            if !selected_ids.contains(prerequisite.as_str()) {
                return Ok(false);
            }
        }
    }
    let mut groups = BTreeMap::<&str, u32>::new();
    for job in &selected {
        if let Some(group) = job.exclusive_group.as_deref() {
            let count = groups.entry(group).or_insert(0);
            *count += 1;
            if *count > 1 {
                return Ok(false);
            }
        }
    }
    let mut by_resource: BTreeMap<&str, Vec<&Job>> = BTreeMap::new();
    for job in &selected {
        for resource in &job.resources {
            by_resource.entry(resource.as_str()).or_default().push(job);
        }
    }
    for jobs in by_resource.values_mut() {
        jobs.sort_by_key(|job| (job.start, job.end));
        for pair in jobs.windows(2) {
            if pair[1].start < pair[0].end {
                return Ok(false);
            }
        }
    }
    for resource in required {
        if !by_resource.contains_key(resource.as_str()) {
            return Ok(false);
        }
    }
    crew_ok(&selected, capacity)
}

fn crew_ok(selected: &[&Job], capacity: i64) -> Result<bool, GoalError> {
    let mut events = BTreeMap::<i64, (i64, i64)>::new();
    for job in selected {
        let start = events.entry(job.start).or_default();
        start.0 = start
            .0
            .checked_add(job.crew)
            .ok_or_else(|| GoalError::Invalid("crew arithmetic overflow".into()))?;
        let end = events.entry(job.end).or_default();
        end.1 = end
            .1
            .checked_add(job.crew)
            .ok_or_else(|| GoalError::Invalid("crew arithmetic overflow".into()))?;
    }
    let mut running = 0i64;
    for (starts, ends) in events.values() {
        running = running
            .checked_sub(*ends)
            .and_then(|value| value.checked_add(*starts))
            .ok_or_else(|| GoalError::Invalid("crew arithmetic overflow".into()))?;
        if running > capacity {
            return Ok(false);
        }
    }
    Ok(true)
}

fn weight(jobs: &[Job], mask: u64) -> Result<u64, GoalError> {
    let mut total = 0u64;
    for (index, job) in jobs.iter().enumerate() {
        if mask & (1u64 << index) != 0 {
            total = total
                .checked_add(job.weight)
                .ok_or_else(|| GoalError::Invalid("weight overflow".into()))?;
        }
    }
    Ok(total)
}

fn selected_ids(jobs: &[Job], mask: u64) -> Vec<String> {
    jobs.iter()
        .enumerate()
        .filter(|(index, _)| mask & (1u64 << index) != 0)
        .map(|(_, job)| job.id.clone())
        .collect()
}
