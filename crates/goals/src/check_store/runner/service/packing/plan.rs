//! Size-only and demand-weighted one-hop planning over one sealed chain.
mod answers;
mod audit;
mod control;
mod decision;
mod first;
mod fixture;
mod modes;
mod recovery;

use super::super::{Result, Run, check};
pub(in crate::check_store::runner::service) use answers::{expected, question};
pub(in crate::check_store::runner::service) use fixture::{
    Fixture, policy, wait_routed, wait_sealed,
};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "packing.plan_modes",
    "packing.plan_control",
    "packing.plan_first",
    "packing.planned",
    "packing.adaptive",
    "packing.plan_cold",
    "packing.plan_recovery",
    "packing.plan_audit",
];

pub(in crate::check_store::runner::service) fn exercise(r: &mut Run<'_>) -> Result<Fixture> {
    let f = check(
        r,
        "packing.plan_modes",
        "planned and adaptive were accepted and echoed; two malformed bindings were refused",
        modes::exercise,
    )?;
    let control = check(
        r,
        "packing.plan_control",
        "the three-frame independent control stored one strictly smaller codec-3 body per version",
        |run| control::exercise(run, &f),
    )?;
    let first = check(
        r,
        "packing.plan_first",
        "temporal greed measured the first legal reference and kept the last version independent",
        |run| first::exercise(run, &f, &control),
    )?;
    let planned = check(
        r,
        "packing.planned",
        "the size-only plan selected the larger first gain and reported its exact saving",
        |run| decision::planned(run, &f, &control, &first),
    )?;
    let adaptive = check(
        r,
        "packing.adaptive",
        "sixteen pinned middle hits selected the second link, protected the middle and kept the cap",
        |run| decision::adaptive(run, &f, &control),
    )?;
    let cold = check(
        r,
        "packing.plan_cold",
        "the demand-free adaptive copy selected the first link and ignored late reads",
        |run| decision::cold(run, &f, &control, &first),
    )?;
    let recovery = check(
        r,
        "packing.plan_recovery",
        "an unclean kill, a rebind and the disabled control kept the sealed plan",
        |run| recovery::exercise(run, &f, &planned),
    )?;
    let observation = check(
        r,
        "packing.plan_audit",
        "the matched representations, decisions, spans and persisted evidence agree",
        |run| {
            audit::exercise(
                run,
                &f,
                &audit::Facts {
                    control: &control,
                    first: &first,
                    planned: &planned,
                    adaptive: &adaptive,
                    cold: &cold,
                    recovery: &recovery,
                },
            )
        },
    )?;
    r.session.packing_plan = Some(observation);
    Ok(f)
}
