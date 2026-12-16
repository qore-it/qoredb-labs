//! Proof sharing over the v18 sealed plan: one verified record serves both
//! dependent frames of one lookup, and the current two-record path is kept as
//! the control on the same fixture.
mod admission;
mod audit;
mod cached;
mod damage;
mod fixture;
mod identity;
mod lookup;
mod rebind;
mod repeat;

use super::{Result, Run, check};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "proof.admission",
    "proof.identity",
    "proof.independent",
    "proof.dependent",
    "proof.adaptive",
    "proof.control",
    "proof.repeated",
    "proof.rebind",
    "proof.cached",
    "proof.damage",
    "proof.audit",
];

pub(super) fn exercise(r: &mut Run<'_>, f: &fixture::Fixture) -> Result<()> {
    check(
        r,
        "proof.admission",
        "shared proofs were accepted on frame and auto reads; two malformed lines were refused",
        |run| admission::exercise(run, f),
    )?;
    let fresh = check(
        r,
        "proof.identity",
        "a ready bind starts at zero; whole and local reads never count proof work",
        |run| identity::exercise(run, f),
    )?;
    let independent = check(
        r,
        "proof.independent",
        "an independent version read one proof record, one frame and no anchor",
        |run| lookup::independent(run, f),
    )?;
    let dependent = check(
        r,
        "proof.dependent",
        "a dependent version with sharing read one record for both verified frames",
        |run| lookup::dependent(run, f),
    )?;
    let adaptive = check(
        r,
        "proof.adaptive",
        "the last version of the adaptive history shared one record for both frames",
        |run| lookup::adaptive(run, f),
    )?;
    let control = check(
        r,
        "proof.control",
        "the same dependent version without sharing read two proof records",
        |run| lookup::control(run, f),
    )?;
    let repeated = check(
        r,
        "proof.repeated",
        "repeated lookups accumulated exactly; a hot tail point and a feed page added nothing",
        |run| repeat::exercise(run, f),
    )?;
    let rebound = check(
        r,
        "proof.rebind",
        "a cold paused rebind reset the counters and repeated the shared lookup",
        |run| rebind::exercise(run, f),
    )?;
    let cached = check(
        r,
        "proof.cached",
        "a whole-object miss taught one transient proof; a hit verified both spans",
        |run| cached::exercise(run, f),
    )?;
    let damaged = check(
        r,
        "proof.damage",
        "a damaged anchor was refused while an independent version still answered",
        |run| damage::exercise(run, f),
    )?;
    let observation = check(
        r,
        "proof.audit",
        "the replay answers, shared and unshared counters, reset and damage agree",
        |run| {
            audit::exercise(
                run,
                &audit::Facts {
                    cached: &cached,
                    fresh: &fresh,
                    independent: &independent,
                    dependent: &dependent,
                    adaptive: &adaptive,
                    control: &control,
                    repeated: &repeated,
                    rebound: &rebound,
                    damaged: &damaged,
                },
            )
        },
    )?;
    r.session.proofs = Some(observation);
    Ok(())
}
