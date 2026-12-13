//! Invert the service requirement for two FIFO streams sharing one publication point.
mod online;
mod solver;

use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};

const MAX_TIME: u64 = 1_000_000_000_000;
const MAX_STATES: usize = 65_536;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub at_ns: u64,
    pub ready_ns: u64,
    pub by_ns: u64,
    pub serial_ns: u64,
    pub held_bytes: u64,
    pub after_other: u32,
    pub hot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub width: u32,
    pub reserve_percent: u32,
    pub frame_ns: u64,
    pub probe_ns: u64,
    pub hold_bytes: u64,
    /// Lane one goes first at tied arrival times under fixed ticketing.
    pub lanes: [Vec<Job>; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Wave {
    pub take: [u32; 2],
    pub start_ns: u64,
    pub end_ns: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub step_ns: u64,
    pub peak_bytes: u64,
    pub end_ns: u64,
    pub waves: Vec<Wave>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub probe_ns: u64,
    pub merge: Option<Schedule>,
    pub ticket: Option<Schedule>,
    pub min_hold_bytes: Option<u64>,
}

fn invalid(s: &str) -> GoalError {
    GoalError::Invalid(s.into())
}

impl Plan {
    pub(crate) fn validate(&self) -> Result<(), GoalError> {
        self.task.validate()?;
        let states = (self.lanes[0].len() + 1).checked_mul(self.lanes[1].len() + 1);
        if self.schema != "qoredb-goals/envelope/v1"
            || !(1..=8).contains(&self.width)
            || !(1..=MAX_TIME).contains(&self.frame_ns)
            || self.probe_ns > MAX_TIME
            || self.reserve_percent >= 100
            || self.hold_bytes == 0
            || !matches!(states, Some(2..=MAX_STATES))
        {
            return Err(invalid("invalid envelope schema, budget or state count"));
        }
        let mut held = 0u64;
        for (side, lane) in self.lanes.iter().enumerate() {
            let mut last = 0;
            for j in lane {
                if j.at_ns < last
                    || j.at_ns >= self.frame_ns
                    || j.ready_ns < j.at_ns
                    || j.ready_ns > MAX_TIME
                    || j.by_ns < j.at_ns
                    || j.by_ns > self.frame_ns
                    || !(1..=MAX_TIME).contains(&j.serial_ns)
                    || j.held_bytes == 0
                    || j.after_other as usize > self.lanes[1 - side].len()
                {
                    return Err(invalid("invalid envelope job or FIFO arrival order"));
                }
                held = held
                    .checked_add(j.held_bytes)
                    .ok_or_else(|| invalid("pending byte overflow"))?;
                last = j.at_ns;
            }
        }
        Ok(())
    }

    pub(crate) fn duration(&self, step: u64, serial: u64) -> u64 {
        ((step + serial) * 100).div_ceil(u64::from(100 - self.reserve_percent))
    }

    /// An event-driven, non-clairvoyant baseline, not a commit protocol.
    pub fn dispatch(&self, timer_ns: u64) -> Result<Option<Schedule>, GoalError> {
        self.validate()?;
        Ok(online::dispatch(self, timer_ns, false))
    }

    /// Leave a second job costing more than the fixed delay in its FIFO.
    pub fn dispatch_limited(&self, timer_ns: u64) -> Result<Option<Schedule>, GoalError> {
        self.validate()?;
        Ok(online::dispatch(self, timer_ns, true))
    }
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(bytes)?;
    p.validate()?;
    let space = solver::Space::new(&p);
    Ok(Report {
        schema: "qoredb-goals/envelope-report/v1".into(),
        task: p.task.clone(),
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        probe_ns: p.probe_ns,
        merge: space.max_step(false),
        ticket: space.max_step(true),
        min_hold_bytes: space.min_hold(),
    })
}

// Once this many bytes have closed, the next over-budget arrival is
// a deadline for the next completion, not a new admission opportunity.
pub(crate) struct Pressure {
    arrivals: Vec<(u64, u64)>,
    prefixes: [Vec<u64>; 2],
}

impl Pressure {
    pub(crate) fn new(p: &Plan) -> Self {
        let mut arrivals: Vec<_> = p
            .lanes
            .iter()
            .flatten()
            .map(|j| (j.at_ns, j.held_bytes))
            .collect();
        arrivals.sort_unstable();
        let mut bytes = 0;
        for (_, n) in &mut arrivals {
            bytes += *n;
            *n = bytes;
        }
        let prefixes = p.lanes.each_ref().map(|lane| {
            let mut history = vec![0];
            for j in lane {
                history.push(history.last().unwrap() + j.held_bytes);
            }
            history
        });
        Self { arrivals, prefixes }
    }

    fn freed(&self, [a, b]: [usize; 2]) -> u64 {
        self.prefixes[0][a] + self.prefixes[1][b]
    }

    pub(crate) fn held(&self, cut: [usize; 2], completion: u64) -> u64 {
        let i = self.arrivals.partition_point(|&(t, _)| t < completion);
        let offered = self.arrivals[..i].last().map_or(0, |a| a.1);
        offered.saturating_sub(self.freed(cut))
    }

    pub(crate) fn until(&self, cut: [usize; 2], cap: u64) -> u64 {
        let limit = self.freed(cut).saturating_add(cap);
        let i = self.arrivals.partition_point(|&(_, n)| n <= limit);
        self.arrivals.get(i).map_or(u64::MAX, |v| v.0)
    }
}
