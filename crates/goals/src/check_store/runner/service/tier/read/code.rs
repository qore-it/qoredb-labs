//! Opt-in four-group coding: even bytes (A), odd bytes (B), A^B and A^x*B.
//! Any two surviving groups reconstruct every routed object.
mod admission;
mod audit;
mod backup;
mod exhaustion;
mod failover;
mod fixture;
mod health;
mod pairs;
mod repair;
mod seed;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "tier.code_admission",
    "tier.code_seed",
    "tier.code_health",
    "tier.code_pairs",
    "tier.code_failover",
    "tier.code_exhaustion",
    "tier.code_repair",
    "tier.code_backup",
    "tier.code_audit",
];

pub(super) use super::super::super::transport::{Host, Peer};
pub(super) use super::super::super::{Result, Run, check, ensure, invalid};
pub(super) use super::fixture::Fixture;
pub(super) use crate::check_store::{tier as evidence, tier_code};

pub(super) fn exercise(r: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let admission = check(
        r,
        "tier.code_admission",
        "healthy and paused degraded coded bindings worked; invalid or exclusive configurations were refused",
        |run| admission::exercise(run, f),
    )?;
    let seeded = check(
        r,
        "tier.code_seed",
        "a verified legacy source seeded all four shards with the earlier object totals",
        |run| seed::exercise(run, f),
    )?;
    let live = check(
        r,
        "tier.code_health",
        "live placement wrote the matched shards and a whole fetch read exactly two pieces",
        |run| health::exercise(run, f, &seeded),
    )?;
    let loss = check(
        r,
        "tier.code_pairs",
        "all six two-group losses answered exactly; fewer than two groups failed closed",
        |run| pairs::exercise(run, f, &live),
    )?;
    let charges = check(
        r,
        "tier.code_failover",
        "a corrupt first group failed over; every pair, short and missing piece was charged once",
        |run| failover::exercise(run, f, &live),
    )?;
    let exhaustion = check(
        r,
        "tier.code_exhaustion",
        "four corrupt shards left no verified coded pair and fenced the server",
        |run| exhaustion::exercise(run, f, &live),
    )?;
    let repaired = check(
        r,
        "tier.code_repair",
        "one target read two donors once and rewrote only itself; scrubs and sources verified the rest",
        |run| repair::exercise(run, f, &live),
    )?;
    let backup = check(
        r,
        "tier.code_backup",
        "a healthy coded backup restored the same local history and left every shard untouched",
        |run| backup::exercise(run, f, &live),
    )?;
    let observation = check(
        r,
        "tier.code_audit",
        "the complete placement, pair, charge and repair evidence was recorded",
        |run| {
            audit::exercise(
                run,
                f,
                &audit::Facts {
                    admission: &admission,
                    seeded: &seeded,
                    live: &live,
                    loss: &loss,
                    charges: &charges,
                    exhaustion: &exhaustion,
                    repair: &repaired,
                    backup: &backup,
                },
            )
        },
    )?;
    r.session.tier_code = Some(observation);
    Ok(())
}
