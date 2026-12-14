//! Exact coverage of a late column under a single prior binary partition.
use super::cover::MAX_BYTES;
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};

mod proof;
pub use proof::exercise;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub records: u32,
    pub row_bytes: u32,
    pub max_depth: u32,
    pub limit_ns: u64,
    pub flight_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Band {
    pub at: u32,
    pub len: u32,
    pub depth: u32,
    pub proof_bytes: u64,
    pub ns: u64,
    pub fits: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub plan_sha256: String,
    pub max_leaf: Vec<u32>,
    pub full_capacity: Vec<u32>,
    pub with_gap: Vec<u32>,
    pub tree: Vec<Band>,
    pub covered: u32,
    pub all: bool,
    pub min_trees: Option<u32>,
    pub prior_index_bytes: u64,
}

impl Plan {
    fn validate(&self) -> Result<(), GoalError> {
        self.task.validate()?;
        if self.schema != "qoredb-goals/field-space/v1"
            || !(1..=256).contains(&self.records)
            || self.row_bytes == 0
            || self.row_bytes > MAX_BYTES / self.records
            || self.max_depth > 16
            || self.limit_ns > 1_000_000_000_000
            || self.flight_ns > 1_000_000_000_000
        {
            return Err(GoalError::Invalid(
                "invalid field scope, depth or budget".into(),
            ));
        }
        Ok(())
    }

    fn band(&self, at: u32, len: u32, depth: u32) -> Band {
        let n = u64::from(self.records);
        let command = 96 + 13 * n;
        let proof_bytes = n * (u64::from(len) + 4 + 48 * u64::from(depth));
        let merges = 2 * (n * (1 + u64::from(depth)) - 1);
        let hash = |bytes: u64| bytes.div_ceil(2) + 160;
        let ns = self.flight_ns
            + proof_bytes.max(command)
            + 128 * merges
            + 2 * n * hash(u64::from(len))
            + hash(command)
            + 160;
        Band {
            at,
            len,
            depth,
            proof_bytes,
            ns,
            fits: ns <= self.limit_ns,
        }
    }

    pub fn one(&self, header: u32) -> Result<Vec<Band>, GoalError> {
        self.validate()?;
        if header == 0
            || header > self.row_bytes
            || (header != self.row_bytes && self.max_depth == 0)
        {
            return Err(GoalError::Invalid("invalid header".into()));
        }
        Ok(if header == self.row_bytes {
            vec![self.band(0, header, 0)]
        } else {
            vec![
                self.band(0, header, 1),
                self.band(header, self.row_bytes - header, 1),
            ]
        })
    }

    fn limit(&self, d: u32) -> u32 {
        let (mut a, mut b) = (0, self.row_bytes + 1);
        while b - a > 1 {
            let m = (a + b) / 2;
            if self.band(0, m, d).fits {
                a = m;
            } else {
                b = m;
            }
        }
        a
    }
}

fn construct(
    p: &Plan,
    limits: &[u32],
    capacity: &[u32],
    out: &mut Vec<Band>,
    at: u32,
    len: u32,
    d: usize,
) {
    if len <= limits[d] || d + 1 == limits.len() || capacity[d + 1] == 0 {
        out.push(p.band(at, len, d as u32));
        return;
    }
    let left = capacity[d + 1].min(len - 1);
    construct(p, limits, capacity, out, at, left, d + 1);
    construct(p, limits, capacity, out, at + left, len - left, d + 1);
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(bytes)?;
    p.validate()?;
    let max_leaf: Vec<_> = (0..=p.max_depth).map(|d| p.limit(d)).collect();
    let mut full = max_leaf.clone();
    let mut gap = vec![0; full.len()];
    for i in (0..p.max_depth as usize).rev() {
        full[i] = max_leaf[i].max(2 * full[i + 1]).min(p.row_bytes);
        gap[i] = (full[i + 1] + gap[i + 1]).min(p.row_bytes);
    }
    let all = full[0] == p.row_bytes;
    let covered = if all { p.row_bytes } else { gap[0] };
    let mut tree = vec![];
    construct(&p, &max_leaf, &full, &mut tree, 0, p.row_bytes, 0);
    if tree.iter().filter(|l| l.fits).map(|l| l.len).sum::<u32>() != covered {
        return Err(GoalError::Invalid("field witness missed its bound".into()));
    }
    let prior_index_bytes = 64 * (2 * u64::from(p.records) * tree.len() as u64 - 1);
    Ok(Report {
        schema: "qoredb-goals/field-space-report/v1".into(),
        task: p.task,
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        max_leaf,
        full_capacity: full,
        with_gap: gap,
        tree,
        covered,
        all,
        prior_index_bytes,
        min_trees: (covered > 0).then(|| p.row_bytes.div_ceil(covered)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn trees(d: usize) -> Vec<Vec<usize>> {
        let mut all = vec![vec![d]];
        if d < 4 {
            let children = trees(d + 1);
            for a in &children {
                for b in &children {
                    all.push([a.as_slice(), b.as_slice()].concat());
                }
            }
        }
        all
    }
    #[test]
    fn every_depth_four_tree_with_and_without_a_gap() {
        let forms = trees(0);
        assert_eq!(forms.len(), 677);
        for row_bytes in [1, 127, 390, 903, 904, 905, 1056, 1057, 12500] {
            for flight_ns in [0, 250, 1000, 5000, 12000] {
                let p = Plan {
                    schema: "qoredb-goals/field-space/v1".into(),
                    task: TaskKey::new("example", "coverage"),
                    records: 8,
                    row_bytes,
                    max_depth: 4,
                    limit_ns: 13896,
                    flight_ns,
                };
                let r = search(&serde_json::to_vec(&p).unwrap()).unwrap();
                let caps: Vec<_> = (0..=4)
                    .map(|d| {
                        (1..=row_bytes)
                            .filter(|&len| p.band(0, len, d).fits)
                            .count() as u32
                    })
                    .collect();
                let expected = forms
                    .iter()
                    .filter(|v| v.len() <= row_bytes as usize)
                    .map(|t| {
                        let widths: Vec<_> = t.iter().map(|&i| caps[i]).collect();
                        let sum = widths.iter().sum::<u32>();
                        let misses = widths.iter().filter(|&&x| x == 0).count() as u32;
                        if misses > 0 {
                            sum.min(row_bytes - misses)
                        } else if sum >= row_bytes {
                            row_bytes
                        } else {
                            sum - widths.iter().min().unwrap()
                        }
                    })
                    .max()
                    .unwrap();
                assert_eq!(r.covered, expected);
            }
        }
    }
    fn brute(p: &Plan, d: u32, n: u32) -> u32 {
        if p.band(0, n, d).fits {
            return n;
        }
        if d == p.max_depth {
            return 0;
        }
        (1..n)
            .map(|i| brute(p, d + 1, i) + brute(p, d + 1, n - i))
            .max()
            .unwrap_or(0)
    }
    #[test]
    fn every_small_partition_agrees() {
        for n in 1..=13 {
            for records in [1, 3, 8] {
                let mut p = Plan {
                    schema: "qoredb-goals/field-space/v1".into(),
                    task: TaskKey::new("example", "column"),
                    records,
                    row_bytes: n,
                    max_depth: 4,
                    limit_ns: 0,
                    flight_ns: 1,
                };
                for d in 0..=p.max_depth {
                    for b in [1, 2, n] {
                        let t = p.band(0, b, d).ns;
                        for limit in [t - 1, t] {
                            p.limit_ns = limit;
                            let s = search(&serde_json::to_vec(&p).unwrap()).unwrap();
                            assert_eq!(s.covered, brute(&p, 0, n));
                            assert_eq!(s.tree.iter().map(|l| l.len).sum::<u32>(), n);
                        }
                    }
                }
            }
        }
    }
}
