//! Fixed membership packet covers for an ordered list of historical windows.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};

pub const WINDOW: usize = 4096;
pub const GUARD: usize = 64;
pub const PATH: usize = 5 * 32;
pub const HEADER: usize = 16;
pub const FIXED: usize = GUARD + PATH + HEADER;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub source: u32,
    pub start: u32,
    pub len: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub cohort: u32,
    pub windows: Vec<Vec<Run>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub record_bytes: u32,
    pub views: Vec<View>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Placement {
    pub masks: Vec<usize>,
    pub peak_bytes: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub record_bytes: u32,
    pub best: Option<Placement>,
    pub first_fit: Option<Placement>,
    pub frontier: Vec<Option<Placement>>,
}

/// Maximal runs in the union of the named immutable source intervals.
pub(crate) fn pool(views: &[View], mask: usize, page: usize) -> (Vec<Run>, usize) {
    let mut input = vec![];
    for (i, view) in views.iter().enumerate() {
        if mask >> i & 1 == 1 {
            input.extend_from_slice(&view.windows[page]);
        }
    }
    let n = input.len();
    input.sort_unstable_by_key(|r| (r.source, r.start));
    let mut out: Vec<Run> = Vec::new();
    for r in input {
        if let Some(last) = out.last_mut()
            && last.source == r.source
            && last.start + last.len >= r.start
        {
            last.len = last.len.max(r.start - last.start + r.len);
        } else {
            out.push(r);
        }
    }
    (out, n)
}

pub fn validate(views: &[View]) -> Result<(), String> {
    if !(1..=12).contains(&views.len()) || !(1..=32).contains(&views[0].windows.len()) {
        return Err("expected 1..12 views and 1..32 windows".into());
    }
    for v in views {
        if v.windows.len() != views[0].windows.len() {
            return Err("non-rectangular window list".into());
        }
        for runs in &v.windows {
            if !(1..=32).contains(&runs.len())
                || runs
                    .iter()
                    .any(|r| r.len == 0 || r.start.checked_add(r.len).is_none())
                || runs.iter().map(|r| u64::from(r.len)).sum::<u64>() > WINDOW as u64
            {
                return Err("invalid or oversized window".into());
            }
        }
    }
    Ok(())
}

fn weight(views: &[View], mask: usize) -> u32 {
    let cohort = views[mask.trailing_zeros() as usize].cohort;
    if views
        .iter()
        .enumerate()
        .any(|(i, v)| mask >> i & 1 == 1 && v.cohort != cohort)
    {
        return u32::MAX;
    }
    let mut peak = 0;
    for page in 0..views[0].windows.len() {
        let (ranges, runs) = pool(views, mask, page);
        let size = FIXED as u32
            + 8 * mask.count_ones()
            + 4 * runs as u32
            + ranges.iter().map(|r| r.len).sum::<u32>();
        peak = peak.max(size);
    }
    peak
}

pub struct Space {
    weights: Vec<u32>,
    pub frontier: Vec<Option<Placement>>,
}

impl Space {
    pub fn build(views: &[View]) -> Result<Self, String> {
        validate(views)?;
        let n = views.len();
        let end = (1 << n) - 1;
        let mut weights = vec![0];
        weights.extend((1..=end).map(|m| weight(views, m)));
        let mut dp = vec![vec![(u32::MAX, 0usize); n + 1]; end + 1];
        dp[0][0] = (0, 0);
        for mask in 1..=end {
            let bit = mask & mask.wrapping_neg();
            let mut group = mask;
            while group != 0 {
                if group & bit != 0 && weights[group] != u32::MAX {
                    let rest = mask ^ group;
                    for k in 0..=rest.count_ones() as usize {
                        let cost = weights[group].max(dp[rest][k].0);
                        if cost != u32::MAX {
                            dp[mask][k + 1] = dp[mask][k + 1].min((cost, group));
                        }
                    }
                }
                group = (group - 1) & mask;
            }
        }
        let frontier = (1..=n)
            .map(|count| {
                let peak_bytes = dp[end][count].0;
                if peak_bytes == u32::MAX {
                    return None;
                }
                let mut m = end;
                let mut masks = vec![];
                for k in (1..=count).rev() {
                    let group = dp[m][k].1;
                    masks.push(group);
                    m ^= group;
                }
                debug_assert_eq!(m, 0);
                Some(Placement { masks, peak_bytes })
            })
            .collect();
        Ok(Self { weights, frontier })
    }

    pub fn best(&self, bytes: u32) -> Option<Placement> {
        self.frontier
            .iter()
            .flatten()
            .find(|p| p.peak_bytes <= bytes)
            .cloned()
    }

    pub fn first_fit(&self, bytes: u32) -> Option<Placement> {
        let mut masks: Vec<usize> = vec![];
        for i in 0..self.frontier.len() {
            let b = 1 << i;
            if self.weights[b] > bytes {
                return None;
            }
            if let Some(m) = masks
                .iter_mut()
                .find(|m| self.weights[**m | b] <= bytes && self.weights[**m | b] != u32::MAX)
            {
                *m |= b;
            } else {
                masks.push(b);
            }
        }
        let peak_bytes = masks.iter().map(|&m| self.weights[m]).max()?;
        Some(Placement { masks, peak_bytes })
    }
}

pub fn search(input: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(input)?;
    p.task.validate()?;
    if p.schema != "qoredb-goals/edge-space/v1" || !(1..=65535).contains(&p.record_bytes) {
        return Err(GoalError::Invalid("invalid edge plan or slot width".into()));
    }
    let s = Space::build(&p.views).map_err(GoalError::Invalid)?;
    Ok(Report {
        schema: "qoredb-goals/edge-space-report/v1".into(),
        task: p.task,
        plan_sha256: sha256_hex(input),
        qualification_evidence: false,
        record_bytes: p.record_bytes,
        best: s.best(p.record_bytes),
        first_fit: s.first_fit(p.record_bytes),
        frontier: s.frontier,
    })
}
