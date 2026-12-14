//! A minimum subset of timestamp witnesses that preserves the winning band at every cut.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub clocks: Vec<i64>,
    pub band: usize,
    pub budget: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Mark {
    pub introduced_at: usize,
    pub position: usize,
    pub time: i64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub marks: Vec<Mark>,
    pub positions: Vec<usize>,
    pub restored: usize,
    pub fits: bool,
}

fn owner(map: &BTreeMap<i64, usize>, t: i64, band: usize) -> Option<usize> {
    map.range(..=t).next_back().map(|(_, &p)| (p - 1) / band)
}

pub fn solve(times: &[i64], band: usize) -> Result<Vec<Mark>, String> {
    if times.is_empty() || times.len() > 65535 || band == 0 || band > 65535 {
        return Err("expected 1..65535 positions and a positive bounded band size".into());
    }
    let mut complete = BTreeMap::new();
    let mut kept = BTreeMap::new();
    let mut out = Vec::new();
    for (i, &t) in times.iter().enumerate() {
        let pos = i + 1;
        let changed = owner(&complete, t, band) != Some(i / band);
        complete.insert(t, pos);
        if !changed {
            continue;
        }
        out.push(Mark {
            introduced_at: pos,
            position: pos,
            time: t,
        });
        kept.insert(t, pos);
        if let Some((&time, &position)) = complete.range((Excluded(t), Unbounded)).next()
            && owner(&kept, time, band) != Some((position - 1) / band)
        {
            kept.insert(time, position);
            out.push(Mark {
                introduced_at: pos,
                position,
                time,
            });
        }
    }
    Ok(out)
}

pub fn search(raw: &[u8]) -> Result<Report, GoalError> {
    let plan: Plan = serde_json::from_slice(raw)?;
    plan.task.validate()?;
    if plan.schema != "qoredb-goals/weave-space/v1" {
        return Err(GoalError::Invalid("invalid weave-space schema".into()));
    }
    let marks = solve(&plan.clocks, plan.band).map_err(GoalError::Invalid)?;
    let mut positions: Vec<_> = marks.iter().map(|m| m.position).collect();
    positions.sort_unstable();
    let restored = marks
        .iter()
        .filter(|m| m.position < m.introduced_at)
        .count();
    Ok(Report {
        schema: "qoredb-goals/weave-space-report/v1".into(),
        task: plan.task,
        plan_sha256: sha256_hex(raw),
        qualification_evidence: false,
        restored,
        positions,
        fits: marks.len() <= plan.budget,
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn correct(t: &[i64], mask: usize, b: usize) -> bool {
        for cut in 1..=t.len() {
            for &s in t {
                let best = |all| {
                    (0..cut)
                        .filter(|&i| t[i] <= s && (all || mask >> i & 1 == 1))
                        .max_by_key(|&i| (t[i], i))
                        .map(|i| i / b)
                };
                if best(true) != best(false) {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn exhaustive_against_all_smaller_masks() {
        for n in 1..=6 {
            for mut code in 0..3usize.pow(n) {
                let times: Vec<_> = (0..n)
                    .map(|_| {
                        let v = [i64::MIN, 0, i64::MAX][code % 3];
                        code /= 3;
                        v
                    })
                    .collect();
                for width in 1..=times.len() {
                    let plan = solve(&times, width).unwrap();
                    let used = plan.iter().fold(0usize, |m, p| m | (1 << (p.position - 1)));
                    assert_eq!(used.count_ones() as usize, plan.len());
                    assert!(correct(&times, used, width), "{times:?}/{width}: {plan:?}");
                    for mask in 0..1usize << n {
                        if mask.count_ones() < used.count_ones() {
                            assert!(
                                !correct(&times, mask, width),
                                "{times:?}/{width}: {plan:?} vs {mask}"
                            );
                        }
                    }
                    for cut in 1..=times.len() {
                        assert!(plan.iter().filter(|m| m.introduced_at == cut).count() <= 2);
                        let pinned = solve(&times[..cut], width).unwrap();
                        assert!(plan.starts_with(&pinned));
                    }
                }
            }
        }
    }

    #[test]
    fn restoring_old_event_not_new_recorded_time() {
        let plan = solve(&[10, 20, 15, 20], 2).unwrap();
        assert_eq!(
            plan.iter()
                .map(|m| (m.introduced_at, m.position))
                .collect::<Vec<_>>(),
            [(1, 1), (3, 3), (3, 2), (4, 4)]
        );
        assert!(!correct(&[10, 20, 15, 20], 0b1101, 2));
        assert!(solve(&[], 1).is_err());
        assert!(solve(&[1], 0).is_err());
    }
}
