//! The one recorded copy-on-write observation, assembled from the six offline
//! shapes and the live, returned and unrequested bindings.
use super::admission::Admission;
use super::live::Swept;
use super::offline::Offline;
use super::returned::Done;
use super::{Control, Fixture, RANGES, Result, STATUSES, ensure, invalid};
use crate::check_store::extent::Sheet;
use crate::check_store::placement;
use crate::check_store::reflink::{ANSWERS, Capability, Observation, validate};

pub(super) struct Facts<'a> {
    pub control: &'a Control,
    pub f: &'a Fixture,
    pub capability: Capability,
    pub admission: &'a Admission,
    pub offline: &'a Offline,
    pub live: &'a Swept,
    pub returned: &'a Done,
}

pub(super) fn exercise(facts: &Facts<'_>) -> Result<Observation> {
    let control = facts.control;
    let sheet = Sheet::derive(&control.objects, super::WIDTH)?;
    let bytes: u64 = control.objects.iter().map(|object| object.length).sum();
    ensure(
        facts.admission.files == sheet.files()
            && facts.admission.coded_bytes == sheet.coded_bytes(),
        "the admission layout is not the derived grouped census",
    )?;
    ensure(
        placement::RANGES == RANGES && facts.control.objects.len() as u64 == RANGES,
        "the shared sixteen-range fixture changed",
    )?;
    if bytes == 0 {
        return Err(invalid("the sealed fixture holds no bytes"));
    }
    let answers = facts.live.answers + facts.returned.answers;
    ensure(
        answers == ANSWERS,
        "the reflink probes did not answer or read the documented counts",
    )?;
    ensure(
        facts.returned.malformed == super::MALFORMED,
        "the malformed return was not the documented one",
    )?;
    let observation = Observation {
        store_id: facts.f.store,
        objects: control.objects.clone(),
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: bytes,
        width: super::WIDTH,
        counts: sheet.counts.clone(),
        files: facts.admission.files,
        coded_bytes: facts.admission.coded_bytes,
        capability: facts.capability,
        single: facts.offline.single.clone(),
        multiple: facts.offline.multiple.clone(),
        wrong_length: facts.offline.wrong_length.clone(),
        all_damaged: facts.offline.all_damaged.clone(),
        missing: facts.offline.missing.clone(),
        withheld: facts.offline.withheld.clone(),
        live: facts.live.live.clone(),
        held: facts.returned.held.clone(),
        returned: facts.returned.returned.clone(),
        pages: facts.offline.pages,
        answers,
        statuses: STATUSES,
        launch_refusals: super::LAUNCH_REFUSALS,
        page_refusals: super::PAGE_REFUSALS,
        malformed: super::MALFORMED,
    };
    ensure(
        facts.admission.refusals == super::LAUNCH_REFUSALS + super::PAGE_REFUSALS,
        "the admission refusals disagree with the recorded count",
    )?;
    validate(&observation)?;
    Ok(observation)
}
