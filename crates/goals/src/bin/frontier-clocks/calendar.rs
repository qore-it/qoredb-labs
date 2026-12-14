//! The original Mix 017 State calendars for both Frontier families.
//!
//! The generator is `mix-study/trace.rs`, reused unchanged. Each calendar is
//! re-derived here from the frozen case flags so a generator change cannot pass
//! as the same original ID.

use crate::spec::{BULK_BODY, FRAME_NS, Family, REPLY_NS, SMALL_BODY, Spec, bulk_offers};
use crate::trace::{Arm, Case, Config, Work};
use qoredb_goals::envelope;

const SMALL_SPAN_NS: u64 = 9_000_000;
const BULK_SPAN_NS: u64 = 6_000_000;
const SMALL_REPLY_NS: u64 = 1_000_000;
const BULK_REPLY_NS: u64 = 8_000_000;
const META_BASE_BYTES: u64 = 128;
const COMMIT_BYTES: u64 = 32;
const PRIVATE_BYTES: u64 = 128;

pub(super) struct Calendar {
    pub family: Family,
    pub position: usize,
    pub id: usize,
    pub case: Case,
    pub work: Work,
    pub plan: envelope::Plan,
}

pub(super) fn all(spec: &Spec, cfg: &Config) -> Result<Vec<Calendar>, String> {
    let mut calendars = Vec::with_capacity(Family::ALL.len() * 64);
    for family in Family::ALL {
        for position in 0..family.len() {
            calendars.push(one(spec, cfg, family, position)?);
        }
    }
    if calendars.len() != 48 + 64 {
        return Err("wrong calendar count".into());
    }
    Ok(calendars)
}

fn one(spec: &Spec, cfg: &Config, family: Family, position: usize) -> Result<Calendar, String> {
    let small = spec.mix_small[family.base() + position / 16];
    let bulk = bulk_offers(small);
    if bulk == 0 {
        return Err(format!("no bulk offer for {small} small positions"));
    }
    let id = 4 * position + 2;
    let arm = [Arm::Journal, Arm::Sliced, Arm::State, Arm::Split][id % 4];
    if arm != Arm::State {
        return Err(format!("id {id} is not a State calendar"));
    }
    let case = Case {
        small,
        bulk,
        burst: id & 32 != 0,
        hot: id & 16 != 0,
        joint: id & 8 != 0,
        private: id & 4 != 0,
        arm,
    };
    let (plan, work) = crate::trace::make(case, cfg);
    verify(spec, cfg, &plan, case)?;
    Ok(Calendar {
        family,
        position,
        id,
        case,
        work,
        plan,
    })
}

/// Re-derive every job from the case flags and the frozen Mix 017 profile.
fn verify(spec: &Spec, cfg: &Config, plan: &envelope::Plan, case: Case) -> Result<(), String> {
    if plan.schema != "qoredb-goals/envelope/v1"
        || plan.task != cfg.task
        || plan.width != spec.width
        || plan.reserve_percent != spec.reserve_pct
        || plan.frame_ns != FRAME_NS
        || plan.probe_ns != spec.probe_ns
        || plan.hold_bytes != spec.pending_bytes
        || plan.lanes[0].len() != case.small
        || plan.lanes[1].len() != case.bulk
    {
        return Err("calendar shape or clock changed".into());
    }
    for (lane, span, deadline) in [
        (0usize, SMALL_SPAN_NS, SMALL_REPLY_NS),
        (1, BULK_SPAN_NS, BULK_REPLY_NS),
    ] {
        let count = [case.small, case.bulk][lane];
        for (id, job) in plan.lanes[lane].iter().enumerate() {
            let at = if case.burst && lane == 1 {
                0
            } else if case.burst {
                (id * 10 / count) as u64 * (span / 10)
            } else {
                id as u64 * span / count as u64
            };
            let hot = lane == 0 && case.hot && id % 4 == 0;
            let joint = lane == 0 && case.joint && id == 4;
            let commit = lane == 1 || id % 4 < 2;
            let payload = if lane == 1 {
                BULK_BODY
            } else if id % 4 == 3 {
                0
            } else {
                SMALL_BODY
            };
            let private = lane == 0 && case.private && id % 4 == 1;
            let meta = META_BASE_BYTES
                + u64::from(commit) * COMMIT_BYTES
                + u64::from(private) * PRIVATE_BYTES;
            let serial = meta + payload + u64::from(hot || joint) * REPLY_NS;
            let by = FRAME_NS.min(at + deadline) - REPLY_NS;
            if job.at_ns != at
                || job.ready_ns != at
                || job.by_ns != by
                || job.serial_ns != serial
                || job.held_bytes != meta + payload
                || job.after_other != u32::from(joint)
                || job.hot != hot
            {
                return Err(format!(
                    "lane {lane} job {id} differs from the frozen calendar"
                ));
            }
        }
    }
    Ok(())
}
