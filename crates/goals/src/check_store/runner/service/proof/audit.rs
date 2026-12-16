//! The one recorded proof observation: every replay answer, the shared and
//! unshared counters, the reset and the damage refusal agree.
use super::super::{Result, Run, ensure};
use super::cached::Cached;
use super::damage::Damaged;
use super::identity::Identity;
use super::rebind::Rebound;
use crate::check_store::proofs::Mode;
use crate::check_store::proofs::{self as evidence, Observation, Reply};

pub(super) struct Facts<'a> {
    pub cached: &'a Cached,
    pub fresh: &'a Identity,
    pub independent: &'a Reply,
    pub dependent: &'a Reply,
    pub adaptive: &'a Reply,
    pub control: &'a Reply,
    pub repeated: &'a Reply,
    pub rebound: &'a Rebound,
    pub damaged: &'a Damaged,
}

pub(super) fn exercise(run: &mut Run<'_>, facts: &Facts<'_>) -> Result<Observation> {
    let plan = run
        .session
        .packing_plan
        .as_ref()
        .ok_or_else(|| super::super::invalid("missing planning controls"))?;
    ensure(
        facts.fresh.fresh.mode == Mode::Frame
            && facts.fresh.whole.mode == Mode::Whole
            && facts.fresh.local.through == 0,
        "a zero snapshot reported another read mode",
    )?;
    let observation = Observation {
        rows: evidence::ROWS,
        head: evidence::HEAD,
        through: evidence::THROUGH,
        ranges: evidence::RANGES,
        width: evidence::WIDTH,
        record_bytes: evidence::record_bytes(evidence::WIDTH)?,
        planned_lengths: plan.planned_lengths,
        adaptive_lengths: plan.adaptive_lengths,
        cache_cold: facts.cached.cold,
        cache_warm: facts.cached.warm,
        cache_whole_bytes: facts.cached.whole_bytes,
        cache_saved_bytes: facts.cached.saved,
        fenced: facts.damaged.fenced,
        fresh: facts.fresh.fresh,
        independent: *facts.independent,
        dependent_shared: *facts.dependent,
        dependent_unshared: *facts.control,
        adaptive_shared: *facts.adaptive,
        repeated: *facts.repeated,
        rebound: facts.rebound.rebound,
        whole: facts.fresh.whole,
        local: facts.fresh.local,
        answers: evidence::ANSWERS,
        repeats: evidence::REPEATS,
        rebinds: evidence::REBINDS,
        refusals: evidence::REFUSALS,
        damaged_refusals: facts.damaged.damaged_refusals,
        intact_matches: facts.damaged.intact_matches,
    };
    ensure(
        facts.rebound.first == facts.rebound.rebound && facts.rebound.fresh == facts.fresh.fresh,
        "the first bind, the reset or the cold rebind disagree",
    )?;
    evidence::validate(true, Some(observation))?;
    Ok(observation)
}
