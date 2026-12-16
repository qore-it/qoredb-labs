//! Grouped extents over the four coded groups and the batched parallel scrub,
//! on the shared sixteen-range v20 fixture and its digest control.
mod admission;
mod answers;
mod audit;
pub(super) mod grouping;
mod layout;
mod recovery;
mod restart;
mod restore;
pub(super) mod tools;
mod workers;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "extent.admission",
    "extent.layout",
    "extent.grouping",
    "extent.answers",
    "extent.restart",
    "worker.parallel",
    "extent.recovery",
    "extent.restore",
    "extent.audit",
];

pub(super) use super::placement::{
    Control, Fixture, Reuse, answers, copy_dir, copy_run, paused, policy, slot_path, slots,
};
pub(super) use super::{Result, Run, check, ensure, invalid};
pub(super) use crate::check_store::extent::{EMPTIED, HELD, INTERVAL_MS, Phase, WIDTH};
pub(super) use crate::check_store::placement::RANGES;

pub(super) fn exercise(r: &mut Run<'_>, reuse: &Reuse) -> Result<()> {
    let control = &reuse.control;
    let fixture = &reuse.fixture;
    let admission = check(
        r,
        "extent.admission",
        "the width was echoed only on a coded bind and four malformed lines were refused",
        |run| admission::exercise(run, fixture, control),
    )?;
    let placed = check(
        r,
        "extent.layout",
        "four grouped extents of 5,5,5,1 reported a durable 64 byte marker, 76 reference bytes per range and one offline reply",
        |run| layout::exercise(run, fixture, control),
    )?;
    let grouped = check(
        r,
        "extent.grouping",
        "four grouped transfers published sixteen ranges whose files, bytes and names match the independent digest control",
        |run| grouping::exercise(run, fixture, control, &placed),
    )?;
    let answered = check(
        r,
        "extent.answers",
        "every grouped range answered its newest version unchanged",
        |run| answers::exercise(run, fixture, &placed),
    )?;
    let restarted = check(
        r,
        "extent.restart",
        "a rebind inherited the durable width and two conflicting widths were refused without a socket",
        |run| restart::exercise(run, fixture, &placed),
    )?;
    let parallel = check(
        r,
        "worker.parallel",
        "one transfer per conventional range and a bounded batched parallel scrub billed its turns, units and lanes without a work-time claim",
        |run| workers::exercise(run, fixture, control, &placed),
    )?;
    let recovered = check(
        r,
        "extent.recovery",
        "one tampered extent file was rewritten whole and a withheld group waited, refused every return and completed on return",
        |run| recovery::exercise(run, fixture, control, &placed),
    )?;
    let restored = check(
        r,
        "extent.restore",
        "backup and restore kept the grouped extents, the durable width and every answer",
        |run| restore::exercise(run, fixture, &placed),
    )?;
    let observation = check(
        r,
        "extent.audit",
        "the width, the four extents, the transfers, the sweeps, the two-group recovery and the restored copy were recorded exactly",
        |_run| {
            audit::exercise(&audit::Facts {
                control,
                admission: &admission,
                placed: &placed,
                grouped: &grouped,
                answered: answered.answered,
                restarted: &restarted,
                parallel: &parallel,
                recovered: &recovered,
                restored: &restored,
                names: grouped.names,
            })
        },
    )?;
    r.session.extent = Some(observation);
    Ok(())
}
