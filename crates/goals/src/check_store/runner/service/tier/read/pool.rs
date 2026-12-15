//! Opt-in rotated triplicate pool: three copies of every routed object, one in
//! each of three distinct pairs of eight caller-provisioned slot directories.
mod admission;
mod audit;
mod charges;
mod donors;
mod fixture;
mod loss;
mod placement;
mod recovery;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "tier.pool_admission",
    "tier.pool_placement",
    "tier.pool_loss",
    "tier.pool_charges",
    "tier.pool_recovery",
    "tier.pool_audit",
];

pub(in crate::check_store) use donors::CHECKS as DONOR_CHECKS;

pub(super) use super::super::super::transport::{Host, Peer};
pub(super) use super::super::super::{Result, Run, check, ensure, invalid};
pub(super) use super::fixture::Fixture;
pub(super) use super::status;
pub(super) use crate::check_store::tier as evidence;
pub(super) use crate::check_store::tier_pool;

pub(super) fn exercise(r: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let admission = check(
        r,
        "tier.pool_admission",
        "healthy and paused degraded bindings worked; invalid or unsafe configurations were refused",
        |run| admission::exercise(run, f),
    )?;
    let built = check(
        r,
        "tier.pool_placement",
        "each routed object kept three identical copies in its three assigned slots",
        |run| placement::exercise(run, f),
    )?;
    let loss = check(
        r,
        "tier.pool_loss",
        "all six paired outages answered exactly; missing all assigned copies failed closed",
        |run| loss::exercise(run, f, &built),
    )?;
    let charges = check(
        r,
        "tier.pool_charges",
        "one and two corrupt copies failed over; three corrupt copies fenced the server",
        |run| charges::exercise(run, f, &built),
    )?;
    let recovery = check(
        r,
        "tier.pool_recovery",
        "offline pages created a lost copy, rebuilt from a verified source and rewrote nothing",
        |run| recovery::exercise(run, f, &built),
    )?;
    let observation = check(
        r,
        "tier.pool_audit",
        "the complete placement, loss, charge and repair evidence was recorded",
        |run| audit::exercise(run, f, &admission, &built, &loss, &charges, &recovery),
    )?;
    r.session.tier_pool = Some(observation);
    let donors = check(
        r,
        "tier.pool_balanced",
        "an unloaded balanced page charged the first placed donor and left unassigned slots idle",
        |run| donors::balanced(run, f, &built),
    )?;
    let page = check(
        r,
        "tier.pool_donor_second",
        "prior loads selected the second donor; a bad body was charged and donor exhaustion refused",
        |run| {
            let page = donors::forced(run, f, &built, &donors)?;
            crate::check_store::donors::validate_recorded(|_| true, Some(observation), Some(page))?;
            Ok(page)
        },
    )?;
    r.session.tier_donors = Some(page);
    Ok(())
}
