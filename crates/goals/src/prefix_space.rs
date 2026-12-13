//! Exact release schedules with a bounded disposable successor and explicit client turns.
mod forward;
mod online;

use crate::{
    GoalError, TaskKey,
    canonical::sha256_hex,
    envelope::{self, Pressure},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Mode {
    Solo,
    Cut,
    Fold,
    Stream,
    Pipeline,
    Public,
    Client,
    Turn,
    Mixed,
    Free,
}

pub const MODES: [Mode; 10] = [
    Mode::Solo,
    Mode::Cut,
    Mode::Fold,
    Mode::Stream,
    Mode::Pipeline,
    Mode::Public,
    Mode::Client,
    Mode::Turn,
    Mode::Mixed,
    Mode::Free,
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub calendar: envelope::Plan,
    pub mode: Mode,
    pub reply_ns: u64,
    pub turn_ns: u64,
    pub mixed_stride: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wave {
    pub order: String,
    pub prepared_ns: u64,
    pub publish_ns: u64,
    pub end_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub step_ns: u64,
    pub end_ns: u64,
    pub peak_bytes: u64,
    pub private_positions: u32,
    pub work_ns: u64,
    pub publication_ns: u64,
    pub overlap_ns: u64,
    pub waves: Vec<Wave>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub mode: Mode,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub probe_ns: u64,
    pub maximum: Option<Schedule>,
    pub probe: Option<Schedule>,
}

#[derive(Clone, Copy, Default)]
struct Clock {
    end: u64,
    hot: u64,
    bulk: u64,
}

#[derive(Clone, Copy)]
struct Job {
    ready: u64,
    by: u64,
    work: u64,
    hot: bool,
    gate: bool,
    joint: bool,
}

struct Model {
    lanes: [Vec<Job>; 2],
    gap: u64,
    width: usize,
    late: bool,
    overlap: bool,
    pressure: Pressure,
    expiry: Vec<u64>,
}

fn invalid(msg: &str) -> GoalError {
    GoalError::Invalid(msg.into())
}

impl Plan {
    fn build(&self) -> Result<Model, GoalError> {
        let p = &self.calendar;
        p.validate()?;
        if self.schema != "qoredb-goals/prefix-space/v1"
            || self.reply_ns > 1_000_000_000_000
            || self.turn_ns > 1_000_000_000_000
            || self.mixed_stride == 0
            || p.lanes[1].iter().any(|j| j.hot || j.after_other != 0)
            || p.lanes[0].iter().any(|j| j.after_other > 1)
        {
            return Err(invalid("invalid prefix plan, clock or dependency shape"));
        }
        use Mode::*;
        let gap = match self.mode {
            Client => self.reply_ns,
            Turn | Mixed => self.reply_ns + self.turn_ns,
            _ => 0,
        };
        let mut ordinal = 0u32;
        let lanes = p.lanes.each_ref().map(|lane| {
            lane.iter()
                .map(|j| {
                    let gate = j.hot
                        && ordinal > 0
                        && (matches!(self.mode, Cut | Public | Client | Turn)
                            || self.mode == Mixed && ordinal.is_multiple_of(self.mixed_stride));
                    ordinal += u32::from(j.hot);
                    Job {
                        ready: j.ready_ns,
                        by: j.by_ns,
                        work: if self.mode == Free {
                            0
                        } else {
                            p.duration(0, j.serial_ns)
                        },
                        hot: j.hot,
                        gate,
                        joint: j.after_other == 1,
                    }
                })
                .collect::<Vec<_>>()
        });
        let pressure = Pressure::new(p);
        let mut expiry = vec![];
        for i in 0..=lanes[0].len() {
            for j in 0..=lanes[1].len() {
                expiry.push(pressure.until([i, j], p.hold_bytes).min(p.frame_ns));
            }
        }
        Ok(Model {
            lanes,
            gap,
            width: if self.mode == Solo {
                1
            } else {
                p.width as usize
            },
            late: matches!(self.mode, Cut | Fold | Free),
            overlap: matches!(self.mode, Solo | Pipeline | Public | Client | Turn | Mixed),
            pressure,
            expiry,
        })
    }

    pub fn solve(&self) -> Result<(Option<Schedule>, Option<Schedule>), GoalError> {
        self.build()?.solve(&self.calendar)
    }

    pub fn at_probe(&self) -> Result<Option<Schedule>, GoalError> {
        self.build()?.probe(&self.calendar)
    }

    /// Publish a ready initial bulk alone, and flush before a tied release.
    pub fn lead(&self) -> Result<Option<Schedule>, GoalError> {
        if self.mode != Mode::Pipeline {
            return Err(invalid("Lead requires Pipeline"));
        }
        self.build()?
            .dispatch(&self.calendar, 0, online::Rule::Lead)
    }

    /// As in Lead, but take a newly released head on a tie.
    pub fn fill(&self) -> Result<Option<Schedule>, GoalError> {
        if self.mode != Mode::Pipeline {
            return Err(invalid("Fill requires Pipeline"));
        }
        self.build()?
            .dispatch(&self.calendar, 0, online::Rule::Fill)
    }

    pub fn dispatch(&self, timer_ns: u64) -> Result<Option<Schedule>, GoalError> {
        if !matches!(self.mode, Mode::Pipeline | Mode::Turn) || timer_ns > 1_000_000_000_000 {
            return Err(invalid(
                "dispatch requires Pipeline or Turn and a bounded timer",
            ));
        }
        self.build()?
            .dispatch(&self.calendar, timer_ns, online::Rule::Greedy)
    }
}

impl Model {
    fn id(&self, [a, b]: [usize; 2]) -> usize {
        a * (self.lanes[1].len() + 1) + b
    }

    fn start(&self, t: Clock, s: u64) -> u64 {
        if self.overlap {
            t.end.saturating_sub(s)
        } else {
            t.end
        }
    }

    fn release(j: Job, t: Clock, cut: [usize; 2], hot: bool) -> Option<u64> {
        if j.joint && cut[1] == 0 || j.gate && hot {
            return None;
        }
        Some(
            j.ready
                .max(if j.gate { t.hot } else { 0 })
                .max(if j.joint { t.bulk } else { 0 }),
        )
    }

    fn next(&self, t: Clock, cut: [usize; 2], hot: bool, bulk: bool, end: u64) -> Clock {
        Clock {
            end,
            hot: if hot { end + self.gap } else { t.hot },
            bulk: if cut[1] == 0 && bulk { end } else { t.bulk },
        }
    }

    fn account(
        &self,
        p: &envelope::Plan,
        step_ns: u64,
        waves: Vec<Wave>,
    ) -> Result<Schedule, GoalError> {
        let mut cut = [0, 0];
        let mut t = Clock::default();
        let s = p.duration(step_ns, 0);
        let mut peak = 0;
        let mut work = 0;
        let mut hidden = 0;
        let mut ahead = 0;
        for w in &waves {
            let mut at = self.start(t, s);
            let mut hot = false;
            let mut after = cut;
            let mut private = 0;
            let mut jobs = Vec::with_capacity(w.order.len());
            if w.order.is_empty() || w.order.len() > self.width {
                return Err(invalid("bad wave width"));
            }
            for symbol in w.order.bytes() {
                let lane = match symbol {
                    b's' => 0,
                    b'b' => 1,
                    _ => return Err(invalid("unknown lane")),
                };
                let j = *self.lanes[lane]
                    .get(after[lane])
                    .ok_or_else(|| invalid("past lane end"))?;
                let ready =
                    Self::release(j, t, cut, hot).ok_or_else(|| invalid("missing final input"))?;
                if self.late {
                    at = at.max(ready);
                }
                hot |= j.hot;
                if w.end_ns > j.by {
                    return Err(invalid("missed deadline"));
                }
                jobs.push((ready, j.work));
                after[lane] += 1;
            }
            for (ready, cost) in jobs {
                at = at.max(ready);
                if at < t.end {
                    hidden += cost.min(t.end - at);
                    private += 1;
                }
                work += cost;
                at += cost;
            }
            if w.prepared_ns != at || w.publish_ns < t.end.max(at) || w.end_ns != w.publish_ns + s {
                return Err(invalid("bad overlap or service duration"));
            }
            peak = peak.max(self.pressure.held(cut, w.end_ns));
            ahead = ahead.max(private);
            t = self.next(t, cut, hot, after[1] != cut[1], w.end_ns);
            cut = after;
        }
        if peak > p.hold_bytes || cut != self.lanes.each_ref().map(Vec::len) {
            return Err(invalid("pending overflow or incomplete calendar"));
        }
        Ok(Schedule {
            step_ns,
            end_ns: t.end,
            peak_bytes: peak,
            private_positions: ahead,
            work_ns: work,
            publication_ns: s * waves.len() as u64,
            overlap_ns: hidden,
            waves,
        })
    }
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(bytes)?;
    let (maximum, probe) = p.solve()?;
    Ok(Report {
        schema: "qoredb-goals/prefix-space-report/v1".into(),
        task: p.calendar.task,
        mode: p.mode,
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        probe_ns: p.calendar.probe_ns,
        maximum,
        probe,
    })
}
