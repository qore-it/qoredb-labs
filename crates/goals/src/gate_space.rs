//! Deadlines and indispensable evidence in a monotone graph of release conditions.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub name: String,
    pub ns: u64,
    pub flights: u32,
    /// Any one alternative suffices. Each alternative requires all its inputs.
    pub paths: Vec<Vec<usize>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub limit_ns: u64,
    pub probe_ns: u64,
    pub nodes: Vec<Action>,
    pub required: Vec<usize>,
    pub disabled: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Witness {
    pub propagation_ns: u64,
    pub end_ns: u64,
    /// (node, selected alternative), None for an external fact.
    pub support: Vec<(usize, Option<usize>)>,
    pub critical: Vec<usize>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Bypass {
    pub omitted: usize,
    pub path: Witness,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub plan_sha256: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub limit_ns: u64,
    pub bypass: Option<Bypass>,
    pub probe: Option<Witness>,
    pub best: Option<Witness>,
    pub miss: Option<Witness>,
    pub unbounded: bool,
}

impl Report {
    pub fn admits(&self) -> bool {
        self.bypass.is_none()
            && self
                .probe
                .as_ref()
                .is_some_and(|p| p.end_ns <= self.limit_ns)
    }
}

const MAX: u64 = 1_000_000_000_000;
fn valid_set(v: &[usize], end: usize) -> bool {
    let mut seen = BTreeSet::new();
    v.iter().all(|&x| x < end && seen.insert(x))
}

fn invalid(s: &str) -> GoalError {
    GoalError::Invalid(s.into())
}

#[derive(Clone, Copy)]
struct Ready {
    end: u64,
    via: Option<usize>,
    last: Option<usize>,
}

impl Plan {
    fn check(&self) -> Result<(), GoalError> {
        self.task.validate()?;
        let n = self.nodes.len();
        if self.schema != "qoredb-goals/gate-space/v1"
            || self.limit_ns > MAX
            || self.probe_ns > MAX
            || !(2..=8192).contains(&n)
            || !(1..=128).contains(&self.required.len())
            || !valid_set(&self.required, n - 1)
            || !valid_set(&self.disabled, n)
        {
            return Err(invalid("invalid gate plan, budget or evidence set"));
        }
        let mut names = BTreeSet::new();
        let mut edges = 0;
        for (i, a) in self.nodes.iter().enumerate() {
            if a.name.is_empty()
                || a.name.len() > 120
                || a.name.chars().any(char::is_control)
                || !names.insert(&a.name)
                || a.ns > MAX
                || a.flights > 1024
                || a.paths.len() > 128
            {
                return Err(invalid("invalid or duplicate action"));
            }
            for route in &a.paths {
                edges += route.len();
                if edges > 65536 || route.is_empty() || !valid_set(route, i) {
                    return Err(invalid(
                        "alternatives must contain distinct earlier dependencies",
                    ));
                }
            }
        }
        Ok(())
    }

    // A fact is unavoidable in a conjunction if any input requires it, and
    // unavoidable across alternatives only if all of them require it.
    fn bypass(&self) -> Option<Bypass> {
        let mut need = vec![0u128; self.nodes.len()];
        for (i, &id) in self.required.iter().enumerate() {
            need[id] = 1u128 << i;
        }
        for (i, node) in self.nodes.iter().enumerate() {
            let inherited = node
                .paths
                .iter()
                .map(|p| p.iter().fold(0, |v, &j| v | need[j]))
                .reduce(|a, b| a & b);
            need[i] |= inherited.unwrap_or(0);
        }
        let bits = *need.last()?;
        let (i, &omitted) = self
            .required
            .iter()
            .enumerate()
            .find(|(i, _)| bits & (1u128 << i) == 0)?;
        let mut off = vec![false; self.nodes.len()];
        off[self.required[i]] = true;
        let path = self.witness(0, &off).expect("avoidable fact has a route");
        Some(Bypass { omitted, path })
    }

    fn outages(&self) -> Vec<bool> {
        let mut off = vec![false; self.nodes.len()];
        for &i in &self.disabled {
            off[i] = true;
        }
        off
    }

    fn evaluate(&self, flight: u64, off: &[bool]) -> Vec<Option<Ready>> {
        let mut clocks: Vec<Option<Ready>> = vec![];
        for (i, node) in self.nodes.iter().enumerate() {
            if off[i] {
                clocks.push(None);
                continue;
            }
            let mut start = None;
            if node.paths.is_empty() {
                start = Some(Ready {
                    end: 0,
                    via: None,
                    last: None,
                });
            }
            for (k, route) in node.paths.iter().enumerate() {
                let max = route.iter().try_fold((0, None), |(t, prev), &id| {
                    let at = clocks[id]?.end;
                    Some(if at > t || prev.is_none() {
                        (at, Some(id))
                    } else {
                        (t, prev)
                    })
                });
                if let Some((end, last)) = max
                    && start.is_none_or(|old| end < old.end)
                {
                    start = Some(Ready {
                        end,
                        via: Some(k),
                        last,
                    });
                }
            }
            clocks.push(start.map(|mut r| {
                r.end += node.ns + u64::from(node.flights) * flight;
                r
            }));
        }
        clocks
    }

    fn witness(&self, flight: u64, off: &[bool]) -> Option<Witness> {
        let clocks = self.evaluate(flight, off);
        let end_ns = clocks.last()?.as_ref()?.end;
        let last = self.nodes.len() - 1;
        let mut chosen = vec![false; self.nodes.len()];
        chosen[last] = true;
        let mut support = vec![];
        for i in (0..=last).rev() {
            if !chosen[i] {
                continue;
            }
            let via = clocks[i]?.via;
            support.push((i, via));
            if let Some(k) = via {
                for &j in &self.nodes[i].paths[k] {
                    chosen[j] = true;
                }
            }
        }
        support.reverse();
        let mut critical = vec![];
        let mut cursor = Some(last);
        while let Some(i) = cursor {
            critical.push(i);
            cursor = clocks[i]?.last;
        }
        critical.reverse();
        Some(Witness {
            propagation_ns: flight,
            end_ns,
            support,
            critical,
        })
    }

    pub fn at(&self, flight: u64) -> Result<Option<Witness>, GoalError> {
        self.check()?;
        if flight > MAX {
            return Err(invalid("propagation outside model"));
        }
        Ok(self.witness(flight, &self.outages()))
    }
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(bytes)?;
    p.check()?;
    let off = p.outages();
    let fits = |flight| {
        p.evaluate(flight, &off)
            .last()
            .is_some_and(|v| v.is_some_and(|r| r.end <= p.limit_ns))
    };
    let mut report = Report {
        schema: "qoredb-goals/gate-space-report/v1".into(),
        plan_sha256: sha256_hex(bytes),
        task: p.task.clone(),
        qualification_evidence: false,
        limit_ns: p.limit_ns,
        bypass: p.bypass(),
        probe: p.witness(p.probe_ns, &off),
        best: None,
        miss: None,
        unbounded: false,
    };
    if !fits(0) {
        report.miss = p.witness(0, &off);
    } else if fits(p.limit_ns + 1) {
        report.unbounded = true;
        report.best = p.witness(p.limit_ns + 1, &off);
    } else {
        let (mut lo, mut hi) = (0, p.limit_ns + 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        report.best = p.witness(lo, &off);
        report.miss = p.witness(hi, &off);
    }
    Ok(report)
}
