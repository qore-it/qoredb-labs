//! The one recorded observation assembled from the bounded placement probes.
use super::Result;
use super::admission::Admission;
use super::control::Control;
use super::marker::Inherited;
use super::modes::Placed;
use super::prefix::Partial;
use crate::check_store::placement::{self, Observation};

pub(super) struct Facts<'a> {
    pub admission: &'a Admission,
    pub control: &'a Control,
    pub cycle: &'a Placed,
    pub balanced: &'a Placed,
    pub names: u64,
    pub inherited: &'a Inherited,
    pub degraded: (u64, u8),
    pub partial: &'a Partial,
    /// The resumed reply, its answered points and its offline status probe.
    pub grown: (crate::check_store::placement::Reported, u64, u64),
}

pub(super) fn exercise(facts: &Facts<'_>) -> Result<Observation> {
    let (grown, grown_answers, grown_status) = facts.grown;
    if grown != facts.balanced.report || grown_answers != placement::RANGES {
        return Err(super::invalid(
            "the resumed placement did not reproduce the full assignment",
        ));
    }
    let o = Observation {
        ranges: placement::RANGES,
        partial: placement::PARTIAL,
        objects: facts.control.objects.clone(),
        control: facts.control.report,
        cycle: facts.cycle.report,
        balanced: facts.balanced.report,
        inherited: facts.inherited.report,
        prefix: facts.partial.report,
        grown,
        answers: facts.cycle.answered,
        degraded_answers: facts.degraded.0,
        available_mask: facts.degraded.1,
        digest_peak_link_bytes: placement::derived(
            placement::Policy::Digest,
            &facts.control.objects,
        )?
        .peak_link_bytes,
        prefix_answers: facts.partial.answered,
        names: facts.names,
        statuses: facts.control.statuses
            + facts.cycle.statuses
            + facts.balanced.statuses
            + facts.inherited.statuses
            + facts.partial.statuses
            + grown_status,
        refusals: facts.admission.refusals,
        conflicts: facts.inherited.conflicts,
    };
    placement::validate(true, Some(o.clone()))?;
    Ok(o)
}
