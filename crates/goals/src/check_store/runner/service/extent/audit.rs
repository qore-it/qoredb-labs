//! The one recorded observation assembled from the bounded extent probes.
use super::layout::Placed;
use super::{
    Control, Result, ensure, invalid, recovery::Recovered, restart::Restarted, workers::Parallel,
};
use crate::check_store::extent::{
    ANSWERS, INDEX_BYTES, Observation, REFERENCE_BYTES, STATUSES, Sheet, WIDTH, validate,
};
use crate::check_store::placement::{self, RANGES};
use crate::check_store::scrub::Status;

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub admission: &'a super::admission::Admission,
    pub placed: &'a Placed,
    pub grouped: &'a super::grouping::Grouped,
    pub answered: u64,
    pub restarted: &'a Restarted,
    pub parallel: &'a Parallel,
    pub recovered: &'a Recovered,
    pub restored: &'a super::restore::Restored,
    pub names: u64,
}

fn swept(status: &Status) -> Result<Status> {
    ensure(
        status.passes >= 1 && status.phase == super::Phase::Scanning,
        "a scrub probe did not complete a sweep",
    )?;
    Ok(status.clone())
}

pub(super) fn exercise(facts: &Facts<'_>) -> Result<Observation> {
    let control = facts.control;
    let placed = facts.placed;
    let layout = placed.layout;
    let sheet = Sheet::derive(&control.objects, WIDTH)?;
    ensure(
        layout.width == WIDTH && layout.extents == sheet.counts.len() as u64,
        "the recorded layout is not the documented grouped one",
    )?;
    let bytes: u64 = control.objects.iter().map(|object| object.length).sum();
    ensure(
        facts.admission.enabled == 1
            && facts.admission.disabled == 1
            && facts.admission.usage == 4
            && facts.admission.refusals == 4
            && facts.admission.malformed == 3,
        "the admission probes are incomplete",
    )?;
    let answers = facts.answered
        + facts.restarted.answered
        + facts.recovered.degraded_answers
        + facts.restored.answered;
    ensure(
        answers == ANSWERS,
        "the extent probes did not answer the documented number of points",
    )?;
    ensure(
        facts.grouped.names == layout.files && facts.names == layout.files,
        "the grouped files were not all named",
    )?;
    if bytes == 0 {
        return Err(invalid("the sealed fixture holds no bytes"));
    }
    let observation = Observation {
        objects: control.objects.clone(),
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: bytes,
        width: WIDTH,
        counts: sheet.counts.clone(),
        files: layout.files,
        coded_bytes: layout.coded_bytes,
        marker_bytes: layout.marker_bytes,
        reference_bytes: REFERENCE_BYTES * RANGES,
        record_bytes: INDEX_BYTES * RANGES,
        legacy: facts.parallel.legacy_layout,
        legacy_workers: facts.parallel.legacy,
        layout,
        layout_workers: placed.workers,
        offline: placed.layout,
        restarted: facts.restarted.layout,
        restarted_workers: facts.restarted.workers,
        restored: facts.restored.layout,
        healthy: swept(&placed.healthy)?,
        repaired: facts.recovered.repaired.clone(),
        repaired_extent: facts.recovered.repaired_extent,
        repaired_slot: facts.recovered.repaired_slot,
        held: facts.recovered.held.clone(),
        emptied_group: facts.recovered.emptied_group,
        complete: facts.recovered.complete.clone(),
        degraded_mask: facts.recovered.degraded_mask,
        parallel: swept(&facts.parallel.status)?,
        parallel_workers: facts.parallel.workers,
        names: facts.names,
        statuses: STATUSES,
        answers,
        degraded_answers: facts.recovered.degraded_answers,
        restored_answers: facts.restored.answered,
        refusals: facts.admission.refusals + facts.recovered.refusals,
        conflicts: facts.restarted.conflicts,
        malformed: facts.admission.malformed + facts.recovered.malformed,
    };
    ensure(
        placement::RANGES == RANGES && facts.restored.names == layout.files,
        "the restore or the shared fixture changed the grouped files",
    )?;
    validate(true, Some(observation.clone()))?;
    Ok(observation)
}
