//! Minimum piecewise-constant routing table for two consecutive history bands.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub early: Vec<i64>,
    pub late: Vec<i64>,
    pub budget: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub from: i64,
    pub lo: u32,
    pub hi: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub from: i64,
    /// Last late prefix length for which the early record is consulted.
    pub through: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub first: i64,
    pub incompatible: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: String,
    pub plan_sha256: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub cells: Vec<Cell>,
    pub segments: Vec<Segment>,
    pub conflicts: Vec<Conflict>,
    pub fits: bool,
}

fn intervals(early: &[i64], late: &[i64]) -> Vec<Cell> {
    let events: BTreeSet<i64> = early
        .iter()
        .chain(late)
        .copied()
        .chain([i64::MIN])
        .collect();
    events
        .into_iter()
        .map(|from| {
            let best = early.iter().copied().filter(|&v| v <= from).max();
            let first = late
                .iter()
                .position(|&t| t <= from && best.is_none_or(|b| t >= b));
            let hi = first.unwrap_or(late.len()) as u32;
            Cell {
                from,
                lo: if best.is_some() { hi } else { 0 },
                hi,
            }
        })
        .collect()
}

fn partition(cells: &[Cell]) -> (Vec<Segment>, Vec<Conflict>) {
    let mut segments = vec![];
    let mut conflicts = vec![];
    let mut start = 0;
    while start < cells.len() {
        let mut max_lo = start;
        let mut min_hi = start;
        let mut end = start + 1;
        while end < cells.len() {
            let c = cells[end];
            if c.lo > cells[min_hi].hi || c.hi < cells[max_lo].lo {
                let incompatible = if c.lo > cells[min_hi].hi {
                    min_hi
                } else {
                    max_lo
                };
                conflicts.push(Conflict {
                    first: cells[incompatible].from,
                    incompatible: c.from,
                });
                break;
            }
            if c.lo > cells[max_lo].lo {
                max_lo = end;
            }
            if c.hi < cells[min_hi].hi {
                min_hi = end;
            }
            end += 1;
        }
        segments.push(Segment {
            from: cells[start].from,
            through: cells[max_lo].lo,
        });
        start = end;
    }
    (segments, conflicts)
}

pub fn solve(early: &[i64], late: &[i64]) -> Result<Vec<Segment>, GoalError> {
    validate(early, late)?;
    Ok(partition(&intervals(early, late)).0)
}

fn validate(early: &[i64], late: &[i64]) -> Result<(), GoalError> {
    if early.is_empty() || late.is_empty() || early.len() + late.len() > 4096 {
        return Err(GoalError::Invalid(
            "expected two nonempty bands totaling at most 4096 positions".into(),
        ));
    }
    Ok(())
}

pub fn search(input: &[u8]) -> Result<Report, GoalError> {
    let plan: Plan = serde_json::from_slice(input)?;
    plan.task.validate()?;
    if plan.schema != "qoredb-goals/select-space/v1" {
        return Err(GoalError::Invalid("invalid selection schema".into()));
    }
    validate(&plan.early, &plan.late)?;
    let cells = intervals(&plan.early, &plan.late);
    let (segments, conflicts) = partition(&cells);
    Ok(Report {
        schema: "qoredb-goals/select-space-report/v1".into(),
        task: plan.task,
        plan_sha256: sha256_hex(input),
        qualification_evidence: false,
        fits: segments.len() <= plan.budget as usize,
        cells,
        segments,
        conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute(cells: &[Cell], k: u32) -> usize {
        if cells.is_empty() {
            return 0;
        }
        (1..=cells.len())
            .filter(|&n| (0..=k).any(|v| cells[..n].iter().all(|x| (x.lo..=x.hi).contains(&v))))
            .map(|n| 1 + brute(&cells[n..], k))
            .min()
            .unwrap()
    }

    #[test]
    fn all_tiny_sequences_match_direct_selection_and_every_partition() {
        for a in 1..=3 {
            for b in 1..=3 {
                for mut bits in 0..3usize.pow((a + b) as u32) {
                    let times: Vec<_> = (0..a + b)
                        .map(|_| {
                            let x = bits % 3;
                            bits /= 3;
                            x as i64 - 1
                        })
                        .collect();
                    let cells = intervals(&times[..a], &times[a..]);
                    let (segments, conflicts) = partition(&cells);
                    assert_eq!(segments.len(), brute(&cells, b as u32));
                    assert_eq!(segments.len(), conflicts.len() + 1);
                    for c in conflicts {
                        let [left, right] = [c.first, c.incompatible]
                            .map(|v| cells.iter().find(|x| x.from == v).unwrap());
                        assert!(left.lo > right.hi || left.hi < right.lo);
                    }
                    for t in [i64::MIN, -2, -1, 0, 1, 2, i64::MAX] {
                        let cell = cells.iter().rfind(|r| r.from <= t).unwrap();
                        for through in 0..=b {
                            let valid = (0..=b).all(|n| {
                                let selected = (0..a + n)
                                    .filter(|&i| times[i] <= t)
                                    .max_by_key(|&i| (times[i], i));
                                selected.is_none_or(|i| (i >= a) == (n > through))
                            });
                            assert_eq!(valid, (cell.lo..=cell.hi).contains(&(through as u32)));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn signed_extremes_and_ties_select_the_later_record() {
        let m = i64::MIN;
        let v = solve(&[m, i64::MAX], &[m, 0, i64::MAX]).unwrap();
        assert_eq!(
            v,
            [
                Segment {
                    from: m,
                    through: 0
                },
                Segment {
                    from: i64::MAX,
                    through: 2
                }
            ]
        );
        assert!(solve(&[], &[2]).is_err());
        assert!(solve(&[0; 4096], &[1]).is_err());
    }
}
