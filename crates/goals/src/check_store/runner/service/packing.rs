//! Sealed-frame packing: the compact-only control, independent Zstandard bodies
//! and one anchored dictionary record per second version of a key.
mod admission;
mod agreement;
mod answers;
mod audit;
mod control;
mod fixture;
pub(super) use fixture::copy_store;
mod independent;
pub(super) mod plan;
mod recovery;
mod retry;
mod temporal;
mod winners;

use super::{Result, Run, check};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "packing.admission",
    "packing.control",
    "packing.independent",
    "packing.temporal",
    "packing.winners",
    "packing.answers",
    "packing.retry",
    "packing.recovery",
    "packing.audit",
];

pub(super) fn exercise(r: &mut Run<'_>) -> Result<()> {
    let f = check(
        r,
        "packing.admission",
        "the disabled and explicit policies were echoed; three malformed command lines were refused",
        admission::exercise,
    )?;
    let control = check(
        r,
        "packing.control",
        "the compact-only control kept the original representation and answered every probe",
        |run| control::exercise(run, &f),
    )?;
    let independent = check(
        r,
        "packing.independent",
        "every sealed frame was installed as one strictly smaller codec-3 body",
        |run| independent::exercise(run, &f, &control),
    )?;
    let temporal = check(
        r,
        "packing.temporal",
        "six independent bodies and six anchored records served a dependent point from at most two spans",
        |run| temporal::exercise(run, &f, &control),
    )?;
    check(
        r,
        "packing.winners",
        "each installed body beat the compact winner and each anchored record saved the required bytes",
        |_run| winners::compare(&control, &independent, &temporal),
    )?;
    check(
        r,
        "packing.answers",
        "both packed copies answered every replayed probe under an operator without the flag",
        |run| agreement::exercise(run, &f, &control.answers),
    )?;
    check(
        r,
        "packing.retry",
        "exact retries returned the same receipts, head and stored bytes with no new batch",
        |run| retry::exercise(run, &f, &temporal),
    )?;
    let recovery = check(
        r,
        "packing.recovery",
        "an unclean kill, a disabled rebind and a portable restore kept the anchored layout",
        |run| recovery::exercise(run, &f, &control.answers),
    )?;
    let observation = check(
        r,
        "packing.audit",
        "the complete control, winner, anchor, retry and restore evidence was recorded",
        |run| {
            audit::exercise(
                run,
                &f,
                &audit::Facts {
                    control: &control,
                    independent: &independent,
                    temporal: &temporal,
                    recovery: &recovery,
                },
            )
        },
    )?;
    r.session.packing = Some(observation);
    Ok(())
}
