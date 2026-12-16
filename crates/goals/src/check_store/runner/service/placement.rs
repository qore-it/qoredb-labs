//! Opt-in coded placement: the digest control, the eight-row cycle and online
//! least-loaded rows over the same four coded groups and sealed objects.
mod admission;
mod audit;
mod control;
mod degrade;
mod fixture;
mod marker;
mod modes;
mod prefix;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "placement.admission",
    "placement.control",
    "placement.cycle",
    "placement.balanced",
    "placement.names",
    "placement.marker",
    "placement.degrade",
    "placement.partial",
    "placement.growth",
    "placement.audit",
];

pub(super) use super::transport::Host;
pub(super) use super::{Result, Run, check, ensure, invalid};
pub(super) use crate::check_store::placement::expected;
pub(super) use control::Control;
pub(super) use fixture::{
    Fixture, Launch, answer, answers, copy_dir, copy_run, hex, host, kept, marks, objects, paused,
    policy, report, slot_path, slots, verify, wait_routed, withhold_group,
};

/// The sealed fixture and its independent digest control, handed on to the
/// code-window checks after the v20 audit has recorded its observation.
pub(crate) struct Reuse {
    pub(crate) fixture: Fixture,
    pub(crate) control: Control,
}

pub(super) fn exercise(r: &mut Run<'_>) -> Result<Reuse> {
    let (f, admission) = check(
        r,
        "placement.admission",
        "the policy was echoed on a coded bind; a plain bind reported none; three malformed lines were refused",
        admission::exercise,
    )?;
    let control = check(
        r,
        "placement.control",
        "the digest control kept the legacy slots and reported no bucket row or marker",
        |run| control::exercise(run, &f),
    )?;
    let cycle = check(
        r,
        "placement.cycle",
        "the cycle placed each role by one row of three ordinal bits and their parity",
        |run| modes::cycle(run, &f, &control),
    )?;
    let balanced = check(
        r,
        "placement.balanced",
        "least-loaded rows took the lowest bucket on a tie and stayed within one piece",
        |run| modes::balanced(run, &f, &control),
    )?;
    let names = check(
        r,
        "placement.names",
        "all three placements held the same .q42 names and role bytes",
        |_run| modes::names(&control, &cycle, &balanced),
    )?;
    let inherited = check(
        r,
        "placement.marker",
        "a flagless rebind inherited the stored cycle; the same mode was repeated and another refused",
        |run| marker::exercise(run, &f, &cycle),
    )?;
    let degraded = check(
        r,
        "placement.degrade",
        "two coded groups were absent; every point verified from the two surviving groups",
        |run| degrade::exercise(run, &f, &cycle),
    )?;
    let partial = check(
        r,
        "placement.partial",
        "the balanced prefix stayed at eight ranges while sealing continued",
        |run| prefix::partial(run, &f, &control),
    )?;
    let grown = check(
        r,
        "placement.growth",
        "the resumed binding wrote only the later positions and returned the full totals",
        |run| prefix::growth(run, &f, &balanced, &partial),
    )?;
    let observation = check(
        r,
        "placement.audit",
        "the three policies, the marker, the prefix and the resumed route were recorded exactly",
        |_run| {
            audit::exercise(&audit::Facts {
                admission: &admission,
                control: &control,
                cycle: &cycle,
                balanced: &balanced,
                names,
                inherited: &inherited,
                degraded,
                partial: &partial,
                grown,
            })
        },
    )?;
    r.session.placement = Some(observation);
    Ok(Reuse {
        fixture: f,
        control,
    })
}
