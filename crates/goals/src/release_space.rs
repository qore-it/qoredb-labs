//! Exact upper bounds on irreversible prefix release in one independent wave.

use crate::canonical::sha256_hex;
use crate::model::validate_token;
use crate::{GoalError, TaskKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod causal;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    schema: String,
    task: TaskKey,
    recovery_positions: u32,
    payload_bytes_per_second: u64,
    useful_bytes_per_position: u64,
    reserve_percent: u8,
    cycle_us: u32,
    layouts: Vec<Layout>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    name: String,
    marks: u32,
    quorum: u32,
    losses: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub recovery_positions: u32,
    pub required_positions: u64,
    pub layouts: Vec<Frontier>,
}

/// A scalar score cannot separate both high sets from both low sets:
/// each witness occurs equally often on each side.
#[derive(Debug, Serialize)]
pub struct Trade {
    pub high: [usize; 2],
    pub low: [usize; 2],
}

#[derive(Debug, Serialize)]
pub struct Frontier {
    pub name: String,
    pub marks: u32,
    pub quorum: u32,
    pub losses: Vec<usize>,
    pub release: Vec<u32>,
    pub count_only: Vec<u32>,
    pub healthy: u32,
    pub guaranteed: u32,
    pub count_guaranteed: u32,
    pub meets: bool,
    pub chain: Vec<usize>,
    pub trade: Option<Trade>,
    pub worst_gap: u32,
}

impl Frontier {
    /// `visible` counts positive marks only. Every other reachable mark
    /// must have been fenced and checked absent, not merely timed out.
    pub fn bounds(&self, visible: usize, missing: usize) -> Option<(u32, u32)> {
        if visible & missing != 0 || !self.losses.iter().any(|l| missing & !l == 0) {
            return None;
        }
        Some((
            *self.release.get(visible)?,
            *self.release.get(visible | missing)?,
        ))
    }
}

fn invalid(reason: &str) -> GoalError {
    GoalError::Invalid(reason.into())
}

impl Plan {
    fn required(&self) -> Result<u64, GoalError> {
        self.task.validate()?;
        if self.schema != "qoredb-goals/release-space/v1"
            || !(1..=16).contains(&self.layouts.len())
            || !(1..=1_000_000).contains(&self.recovery_positions)
            || self.payload_bytes_per_second == 0
            || self.useful_bytes_per_position == 0
            || self.cycle_us == 0
            || self.reserve_percent >= 100
        {
            return Err(invalid("invalid release plan schema, bounds or rates"));
        }
        let mut names = BTreeSet::new();
        for layout in &self.layouts {
            layout.validate()?;
            if !names.insert(&layout.name) {
                return Err(invalid("duplicate release layout"));
            }
        }
        let payload = u128::from(self.payload_bytes_per_second) * u128::from(self.cycle_us) * 100;
        let capacity = u128::from(self.useful_bytes_per_position)
            * 1_000_000
            * u128::from(100 - self.reserve_percent);
        u64::try_from(payload.div_ceil(capacity)).map_err(|_| invalid("required width overflow"))
    }
}

impl Layout {
    fn validate(&self) -> Result<(), GoalError> {
        validate_token("layout", &self.name)?;
        if !(3..=12).contains(&self.marks)
            || !(self.marks / 2 + 1..=self.marks).contains(&self.quorum)
            || !(1..=64).contains(&self.losses.len())
        {
            return Err(invalid("invalid marks, majority or loss count"));
        }
        let full = (1 << self.marks) - 1;
        let mut covered = 0;
        for (i, &loss) in self.losses.iter().enumerate() {
            if loss == 0 || loss > full || loss.count_ones() >= self.quorum {
                return Err(invalid("invalid loss mask or hidden quorum"));
            }
            for &other in &self.losses[..i] {
                if (other & loss) == other || (other & loss) == loss {
                    return Err(invalid("supply distinct maximal loss masks only"));
                }
            }
            covered |= loss;
        }
        if covered != full {
            return Err(invalid("unpriced infallible witness"));
        }
        Ok(())
    }

    fn solve(self, cap: u32, required: u64) -> Frontier {
        let full = (1usize << self.marks) - 1;
        let max_loss = self.losses.iter().map(|m| m.count_ones()).max().unwrap();
        let mut release = vec![0; full + 1];
        let mut count_only = vec![0; full + 1];
        let mut via = vec![0; full + 1];
        for set in 1..=full {
            let size = set.count_ones();
            if size < self.quorum {
                continue;
            }
            // Each effective deletion leads to a proper subset already solved.
            let loss = *self
                .losses
                .iter()
                .filter(|&&l| set & l != 0)
                .min_by_key(|&&l| release[set & !l])
                .unwrap();
            release[set] = release[set & !loss] + cap;
            via[set] = loss;
            count_only[set] = (size + 1 - self.quorum).div_ceil(max_loss) * cap;
        }
        let mut chain = Vec::new();
        let mut cursor = full;
        while via[cursor] != 0 {
            chain.push(via[cursor]);
            cursor &= !via[cursor];
        }
        let survivors: Vec<_> = self.losses.iter().map(|loss| full ^ loss).collect();
        let minimum = |table: &[u32]| survivors.iter().map(|&s| table[s]).min().unwrap();
        let guaranteed = minimum(&release);
        let count_guaranteed = minimum(&count_only);
        let trade = (guaranteed > count_guaranteed)
            .then(|| trade(&survivors, &release, guaranteed))
            .flatten();
        let mut worst_gap = 0;
        for set in 0..=full {
            for &loss in &self.losses {
                worst_gap = worst_gap.max(release[set] - release[set & !loss]);
            }
        }
        Frontier {
            name: self.name,
            marks: self.marks,
            quorum: self.quorum,
            losses: self.losses,
            healthy: release[full],
            guaranteed,
            count_guaranteed,
            meets: u64::from(guaranteed) >= required,
            release,
            count_only,
            chain,
            trade,
            worst_gap,
        }
    }
}

fn trade(survivors: &[usize], release: &[u32], threshold: u32) -> Option<Trade> {
    for (i, &a) in survivors.iter().enumerate() {
        for &b in &survivors[..i] {
            let shared = a & b;
            let different = a ^ b;
            let mut part = different;
            loop {
                let x = shared | part;
                let y = shared | (different ^ part);
                if release[x] < threshold && release[y] < threshold {
                    return Some(Trade {
                        high: [a, b],
                        low: [x, y],
                    });
                }
                if part == 0 {
                    break;
                }
                part = (part - 1) & different;
            }
        }
    }
    None
}

/// Bounds apply to a preinstalled manifest, not arbitrary overlapping proposals.
pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let plan: Plan = serde_json::from_slice(bytes)?;
    let required_positions = plan.required()?;
    Ok(Report {
        schema: "qoredb-goals/release-report/v1",
        task: plan.task,
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        recovery_positions: plan.recovery_positions,
        required_positions,
        layouts: plan
            .layouts
            .into_iter()
            .map(|l| l.solve(plan.recovery_positions, required_positions))
            .collect(),
    })
}
