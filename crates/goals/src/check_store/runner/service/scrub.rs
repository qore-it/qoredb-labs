//! Automatic coded scrub: an unrequested coded binding reports nothing, a
//! running binding repeats fixed-prefix sweeps and one whole missing group
//! waits for an explicit return on the same sixteen sealed objects.
mod admission;
mod audit;
mod degraded;
mod healthy;
mod reset;
mod returned;
mod tools;
mod waiting;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "scrub.admission",
    "scrub.healthy",
    "scrub.repair",
    "scrub.degraded",
    "scrub.waiting",
    "scrub.return",
    "scrub.reset",
    "scrub.audit",
];

pub(super) use super::placement::{
    Control, Fixture, Host, Launch, answers, copy_dir, copy_run, hex, host, kept, marks, paused,
    slot_path, slots, verify,
};
pub(super) use super::transport::Peer;
pub(super) use super::{Result, Run, check, ensure, invalid};
pub(super) use crate::check_store::placement::RANGES;
pub(super) use crate::check_store::scrub::{self, Phase, Status, role_slot, scrub_interval};

/// The group whose pieces are removed while both replacement directories stay.
const EMPTIED: u8 = 1;
/// The group whose two slot directories are hidden before the bind.
const HELD: u8 = 3;
/// The interval both healthy fixtures request.
const INTERVAL: u64 = 1;
/// The per-bind reset interval: one step, then a long wait.
const RESET_MS: u64 = scrub::MAX_SCRUB_MS;

pub(super) fn exercise(r: &mut Run<'_>, reuse: &super::placement::Reuse) -> Result<()> {
    let control = &reuse.control;
    let fixture = &reuse.fixture;
    let admission = check(
        r,
        "scrub.admission",
        "the interval was echoed only on request, a plain coded bind reported a disabled scrub and three malformed lines were refused",
        |run| admission::exercise(run, fixture, control),
    )?;
    let healthy = check(
        r,
        "scrub.healthy",
        "fixed-prefix sweeps repeated with every charge derived from the sealed objects and no shard rewritten",
        |run| healthy::healthy(run, fixture, control),
    )?;
    let repaired = check(
        r,
        "scrub.repair",
        "a tampered shard was detected and rewritten from two verified helpers",
        |run| healthy::repaired(run, fixture, control),
    )?;
    let held = check(
        r,
        "scrub.degraded",
        "one whole missing group parked waiting after the three available groups were checked, written and read back",
        |run| degraded::exercise(run, fixture, control),
    )?;
    let held = check(
        r,
        "scrub.waiting",
        "a held group was never credited and every malformed return was refused while the service stayed degraded",
        |run| waiting::exercise(run, fixture, held),
    )?;
    let complete = check(
        r,
        "scrub.return",
        "restored directories plus one explicit return verified the held group, completed the bind and left foreground degraded",
        |run| returned::exercise(run, fixture, control, held),
    )?;
    let reset = check(
        r,
        "scrub.reset",
        "an empty routed prefix bound idle and uncharged; a rebind reset every counter and the held group",
        |run| reset::exercise(run, fixture, &complete),
    )?;
    let observation = check(
        r,
        "scrub.audit",
        "both sweep shapes, the automatic pass, the return, the resets and every per-slot charge were recorded exactly",
        |_run| {
            audit::exercise(&audit::Facts {
                control,
                admission: &admission,
                healthy: &healthy,
                repaired: &repaired,
                complete: &complete,
                reset: &reset,
            })
        },
    )?;
    r.session.scrub = Some(observation);
    Ok(())
}
