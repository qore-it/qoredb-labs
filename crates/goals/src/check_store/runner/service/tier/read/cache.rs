//! Demand-driven transient proof cache over unproved external sparse reads.
mod admission;
mod damage;
mod eviction;
mod isolation;
mod limits;
mod miss_hit;
mod paused;
mod restart;
mod shared;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "tier.cache_admission",
    "tier.cache_miss_hit",
    "tier.cache_limits",
    "tier.cache_eviction",
    "tier.cache_isolation",
    "tier.cache_paused",
    "tier.cache_restart",
    "tier.cache_damage",
];

pub(super) use super::super::super::{Host, Peer, Result, Run, check, ensure, history, transport};
pub(super) use super::super::files;
pub(super) use super::fixture::{Fixture, fresh};
pub(super) use super::{backfill, status};
pub(super) use transport::FrameBinding;

use shared::Facts;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, filled: &backfill::Filled) -> Result<()> {
    check(
        run,
        "tier.cache_admission",
        "auto echoed a bounded budget; whole, frame and refusals stayed flat",
        |run| admission::exercise(run, f),
    )?;
    let hits = check(
        run,
        "tier.cache_miss_hit",
        "one cold whole fetch then same-range hits charged selected frames",
        |run| miss_hit::exercise(run, f),
    )?;
    let limits = check(
        run,
        "tier.cache_limits",
        "an undersized budget and a one-position range bypassed admission",
        |run| limits::exercise(run, f),
    )?;
    let eviction = check(
        run,
        "tier.cache_eviction",
        "protected promotion, eviction and a changed hot set moved exactly",
        |run| eviction::exercise(run, f),
    )?;
    let isolation = check(
        run,
        "tier.cache_isolation",
        "feeds, audits, forced scans and local reads touched no cache entry",
        |run| isolation::exercise(run, f),
    )?;
    check(
        run,
        "tier.cache_paused",
        "a paused auto bind cached reads but kept its durable prefix empty",
        |run| paused::exercise(run, f),
    )?;
    let restart = check(
        run,
        "tier.cache_restart",
        "restart cleared the cache; durable proofs won without touching it",
        |run| restart::exercise(run, f, filled),
    )?;
    let facts = Facts {
        hits,
        eviction,
        limits,
        isolation,
        restart,
    };
    let observation = check(
        run,
        "tier.cache_damage",
        "a warmed selected frame was reverified; damage failed closed and fenced",
        |run| damage::exercise(run, f, &facts),
    )?;
    run.session.tier_cache = Some(observation);
    Ok(())
}
