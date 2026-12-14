//! One hot-clock row: the exact maximum step plus independent feasibility checks.
//!
//! The forward solver in `prefix_space` finds the largest integer publication
//! step, `prefix-audit/reverse.rs` re-derives the same boundary backwards (a fit
//! at the maximum and a refusal one nanosecond later, or a refusal at zero), and
//! `prefix-audit/witness.rs` replays the concrete waves that are retained. That
//! replay hardcodes the 20% reserve and the 32 us probe, both pinned by
//! `Spec::check`, so the reused witness cannot silently check another clock.

use crate::spec::{BULK_BODY, Index, PROBE_NS, Spec};
use crate::{price, reverse, witness};
use qoredb_goals::{canonical::digest_of, envelope, prefix_space::Schedule};
use serde::Serialize;
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Serialize)]
pub(super) struct Stamp {
    pub step: u64,
    pub end: u64,
    pub waves: usize,
    pub held: u64,
    pub private: u32,
    pub work: u64,
    pub authority: u64,
    pub overlap: u64,
}

#[derive(Serialize)]
pub(super) struct Rule {
    pub fits: bool,
    pub path: Option<Stamp>,
}

#[derive(Serialize)]
pub(super) struct Proof {
    pub mode: &'static str,
    pub bulk_ns: u64,
    pub index: Index,
    pub index_ns: u64,
    /// Bytes already offered at the origin by this priced calendar.
    pub origin_bytes: u64,
    pub max: Option<Schedule>,
    pub probe: Option<Stamp>,
    pub greedy: Option<Rule>,
    pub fill: Option<Rule>,
    /// Independent verifications: the retained maximum replay, reverse
    /// feasibility at the maximum and one nanosecond later (or at zero when the
    /// calendar is impossible), the probe replay, and the online controls.
    pub checks: u32,
}

fn stamp(schedule: &Schedule) -> Stamp {
    Stamp {
        step: schedule.step_ns,
        end: schedule.end_ns,
        waves: schedule.waves.len(),
        held: schedule.peak_bytes,
        private: schedule.private_positions,
        work: schedule.work_ns,
        authority: schedule.publication_ns,
        overlap: schedule.overlap_ns,
    }
}

fn rule(path: &Option<Schedule>) -> Rule {
    Rule {
        fits: path.is_some(),
        path: path.as_ref().map(stamp),
    }
}

pub(super) fn solve(
    base: &envelope::Plan,
    spec: &Spec,
    mode: &'static str,
    bulk_ns: u64,
    index: Index,
) -> Result<Proof> {
    let plan = price::plan(base, spec, mode, bulk_ns, index)?;
    let origin_bytes = price::at_origin(&plan.calendar);
    let (max, probe) = plan.solve()?;
    let mut checks = 0;
    let at = format!("{mode}/{bulk_ns}/{index:?}");
    if origin_bytes > spec.pending_bytes && max.is_some() {
        return Err(format!("{at}: a schedule survived an overflowing pending charge").into());
    }
    match &max {
        Some(schedule) => {
            if schedule.step_ns > plan.calendar.frame_ns {
                return Err(format!("{at}: step above the frame").into());
            }
            witness::check(&plan.calendar, mode, schedule, false)?;
            checks += 1;
            if !reverse::feasible(&plan.calendar, mode, schedule.step_ns) {
                return Err(format!("{at}: reverse rejects the reported maximum").into());
            }
            if reverse::feasible(&plan.calendar, mode, schedule.step_ns + 1) {
                return Err(format!("{at}: reverse admits one more nanosecond").into());
            }
            checks += 2;
        }
        None => {
            if reverse::feasible(&plan.calendar, mode, 0) {
                return Err(format!("{at}: reverse admits a schedule the solver refused").into());
            }
            checks += 1;
        }
    }
    if probe.is_some() != max.as_ref().is_some_and(|s| s.step_ns >= PROBE_NS) {
        return Err(format!("{at}: probe presence disagrees with the maximum").into());
    }
    if let Some(schedule) = &probe {
        if schedule.step_ns != PROBE_NS {
            return Err(format!("{at}: probe schedule is not at 32 us").into());
        }
        witness::check(&plan.calendar, mode, schedule, false)?;
        checks += 1;
    }
    // An online rule may never beat the exact solution at the frozen probe.
    let probe_missing = probe.is_none();
    let greedy = if matches!(mode, "Pipeline" | "Turn") {
        let path = plan.dispatch(0)?;
        witness::timer(&plan.calendar, mode, 0, "Greedy", &path)?;
        checks += 1;
        Some(rule(&path))
    } else {
        None
    };
    let fill = if mode == "Pipeline" {
        let path = plan.fill()?;
        let replay = witness::fill_digest(&plan.calendar)?;
        if path.as_ref().map(|s| digest_of(&s.waves)).transpose()? != replay {
            return Err(format!("{at}: independent Fill replay disagrees").into());
        }
        checks += 1;
        Some(rule(&path))
    } else {
        None
    };
    if probe_missing
        && (greedy.as_ref().is_some_and(|r| r.fits) || fill.as_ref().is_some_and(|r| r.fits))
    {
        return Err(format!("{at}: causal dispatch beat the exact probe").into());
    }
    Ok(Proof {
        mode,
        bulk_ns,
        index,
        index_ns: spec.index_ns(index, BULK_BODY),
        origin_bytes,
        max,
        probe: probe.as_ref().map(stamp),
        greedy,
        fill,
        checks,
    })
}
