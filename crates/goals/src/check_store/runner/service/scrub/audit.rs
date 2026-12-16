//! The one recorded observation assembled from the bounded scrub probes.
use super::{
    Control, EMPTIED, RANGES, RESET_MS, Result, admission::Admission, ensure, healthy, invalid,
};
use crate::check_store::scrub::{Observation, RECORD_BYTES, ROUTE_BYTES, validate};

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub admission: &'a Admission,
    pub healthy: &'a healthy::Swept,
    pub repaired: &'a healthy::Repaired,
    pub complete: &'a super::returned::Returned,
    pub reset: &'a super::reset::Reset,
}

pub(super) fn exercise(facts: &Facts<'_>) -> Result<Observation> {
    let control = facts.control;
    let admission = facts.admission;
    ensure(
        admission.enabled == 1 && admission.disabled == 1 && admission.usage == 3,
        "the scrub admission probes are incomplete",
    )?;
    ensure(
        facts.repaired.range == 1 && facts.repaired.role < 4,
        "the repaired piece is not the documented one",
    )?;
    let object_bytes: u64 = control.objects.iter().map(|object| object.length).sum();
    let allowed = facts.healthy.answers + facts.repaired.answers + facts.complete.answers;
    let observation = Observation {
        objects: control.objects.clone(),
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        object_bytes,
        directory_bytes: facts.healthy.directory_bytes,
        external_bytes: facts.healthy.status.external_bytes,
        route_bytes: ROUTE_BYTES,
        record_bytes: RECORD_BYTES,
        disabled: admission.status.clone(),
        healthy: facts.healthy.status.clone(),
        repaired: facts.repaired.status.clone(),
        repaired_range: facts.repaired.range,
        repaired_role: facts.repaired.role,
        held: facts.complete.held.clone(),
        emptied_group: EMPTIED,
        complete: facts.complete.status.clone(),
        degraded_mask: facts.complete.mask,
        idle: facts.reset.idle.clone(),
        rebound: facts.reset.rebound.clone(),
        reset_ms: RESET_MS,
        names: facts.complete.names,
        files: facts.complete.files,
        bytes: facts.complete.bytes,
        answers: allowed,
        refusals: admission.refusals + facts.complete.refusals + facts.reset.refusals,
        malformed: facts.complete.malformed,
    };
    if observation.directory_bytes == 0 {
        return Err(invalid("the tier reported no directory bytes"));
    }
    validate(true, Some(observation.clone()))?;
    Ok(observation)
}
