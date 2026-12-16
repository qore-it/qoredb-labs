//! Opt-in copy-on-write replacement of one damaged grouped extent file: the
//! local clone probe, six offline page shapes, one live sweep and one return,
//! all on the shared v23 sixteen-range fixture and its digest control.
mod admission;
mod audit;
mod live;
mod offline;
mod probe;
mod returned;
mod tools;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "reflink.admission",
    "reflink.offline",
    "reflink.live",
    "reflink.return",
    "reflink.audit",
];

pub(super) use super::extent::{
    Control, Fixture, RANGES, answers, copy_dir, copy_run, paused, policy, slots,
};
pub(super) use super::{Result, Run, check, ensure, invalid};
pub(super) use crate::check_store::reflink::{
    Capability, EMPTIED, HELD, INTERVAL_MS, LAUNCH_REFUSALS, MALFORMED, PAGE_REFUSALS, STATUSES,
    WIDTH,
};
pub(super) use crate::check_store::scrub::Phase;

pub(super) fn exercise(r: &mut Run<'_>, reuse: &super::placement::Reuse) -> Result<()> {
    let control = &reuse.control;
    let fixture = &reuse.fixture;
    let (capability, admission) = check(
        r,
        "reflink.admission",
        "the native clone probe, explicit and inherited layouts, plain bind and four invalid requests matched",
        |run| {
            Ok((
                probe::capability(run)?,
                admission::exercise(run, fixture, control)?,
            ))
        },
    )?;
    let offline = check(
        r,
        "reflink.offline",
        "six targeted pages matched the derived donor reads, damaged pieces, writes and read-backs",
        |run| offline::exercise(run, fixture, control, capability, &admission),
    )?;
    let live = check(
        r,
        "reflink.live",
        "the live sweep billed the one eligible file it rewrote, restored its bytes and answered every range",
        |run| live::exercise(run, fixture, control, capability, &admission),
    )?;
    let returned = check(
        r,
        "reflink.return",
        "an empty group was recreated without clone credit; the damaged returning group was repaired only after explicit return",
        |run| returned::exercise(run, fixture, control, capability, &admission),
    )?;
    let observation = check(
        r,
        "reflink.audit",
        "the capability probe, the six page shapes, the live and returned records and every refusal were recorded exactly",
        |_run| {
            audit::exercise(&audit::Facts {
                control,
                f: fixture,
                capability,
                admission: &admission,
                offline: &offline,
                live: &live,
                returned: &returned,
            })
        },
    )?;
    r.session.reflink = Some(Box::new(observation));
    Ok(())
}
