//! A verified second copy of the externally routed prefix. Every sweep reads
//! both copies, renews a missing or damaged one from the verified donor and
//! charges only the bytes it actually read and wrote.
mod admission;
mod answers;
mod audit;
mod charges;
mod fixture;
mod partial;
mod paused;
mod protect;
mod recover;
mod refuse;
mod repair;
mod restart;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "tier.mirror_admission",
    "tier.mirror_pass",
    "tier.mirror_partial",
    "tier.mirror_restart",
    "tier.mirror_paused",
    "tier.mirror_recover",
    "tier.mirror_repair",
    "tier.mirror_charges",
    "tier.mirror_refuse",
    "tier.mirror_answers",
    "tier.mirror_audit",
];

pub(super) use super::super::super::transport::FrameBinding;
pub(super) use super::super::super::transport::{Host, Peer};
pub(super) use super::super::super::{Result, Run, check, ensure, invalid};
pub(super) use super::fixture::Fixture;
pub(super) use super::status;
pub(super) use crate::bench_server::process::MirrorBinding;
pub(super) use crate::bench_server::protocol::{Mirror, MirrorOptions, TIER_READ_AUTO};

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let admission = check(
        run,
        "tier.mirror_admission",
        "readiness echoed the mirror object, defaults and every read mode; disabled stayed flat",
        |run| admission::exercise(run, f),
    )?;
    let protect = check(
        run,
        "tier.mirror_pass",
        "the first range was immediate; a completing bind and healthy repeat had exact charges",
        |run| protect::exercise(run, f),
    )?;
    let partial = check(
        run,
        "tier.mirror_partial",
        "a capped bind protected one whole range, stayed limited and rewrote nothing",
        |run| partial::exercise(run, f),
    )?;
    let restart = check(
        run,
        "tier.mirror_restart",
        "a restart verified both copies without rewriting any object",
        |run| restart::exercise(run, f, &protect),
    )?;
    let paused = check(
        run,
        "tier.mirror_paused",
        "a paused tier binding protected the routed prefix without moving anything",
        |run| paused::exercise(run, f),
    )?;
    let recover = check(
        run,
        "tier.mirror_recover",
        "missing and damaged copies on either side were renewed from the verified donor",
        |run| recover::exercise(run, f),
    )?;
    let repair = check(
        run,
        "tier.mirror_repair",
        "the offline command recovered bounded pages, endpoints and a missing primary",
        |run| repair::exercise(run, f),
    )?;
    let charges = check(
        run,
        "tier.mirror_charges",
        "exact reads and writes matched the shared sweep and beat a second donor read",
        |run| charges::exercise(run, f),
    )?;
    let refuse = check(
        run,
        "tier.mirror_refuse",
        "missing donors, unsafe links, overlapping paths and missing readiness evidence were refused",
        |run| refuse::exercise(run, f),
    )?;
    let answers = check(
        run,
        "tier.mirror_answers",
        "ordinary answers, audit and old read counters stayed exact in every read mode",
        |run| answers::exercise(run, f),
    )?;
    let facts = audit::Facts {
        admission: &admission,
        protect: &protect,
        partial: &partial,
        restart: &restart,
        paused: &paused,
        recover: &recover,
        repair: &repair,
        charges: &charges,
        refuse: &refuse,
        answers: &answers,
    };
    let observation = check(
        run,
        "tier.mirror_audit",
        "the complete protection, renewal and independence evidence was recorded",
        |run| audit::exercise(run, f, &facts),
    )?;
    run.session.tier_mirror = Some(observation);
    Ok(())
}
