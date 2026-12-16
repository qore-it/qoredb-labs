//! Code-window placement: all sixteen masks chosen on transfer (`online`) and
//! the frozen first choice of a rolling nine (`window`) on the sealed history
//! the v20 coded placement checks completed.
mod admission;
mod audit;
mod degrade;
mod legacy;
mod recover;
mod restart;
mod routed;
mod tools;

pub(super) use crate::bench_server::frame_inventory::window::Plan;
pub(super) use crate::bench_server::process::SocketDir;
pub(super) use crate::bench_server::protocol::CODE_PLACEMENT_BALANCED;
pub(super) use crate::check_store::placement::{self, Object, Policy, RANGES, Reported, model};
pub(super) use crate::check_store::window::{
    FIELDS, LEGACY_FIELDS, Layout, Mode, Observation, Window, expected_layout, expected_window,
    schedule, validate, widths,
};

pub(super) use super::placement::{
    Control, Fixture, Host, Launch, Reuse, answers, copy_dir, host, paused, policy, report, slots,
    wait_routed, withhold_group,
};
pub(super) use super::transport::Peer;
pub(super) use super::{Result, Run, check, ensure, invalid};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "window.admission",
    "window.online",
    "window.window",
    "window.legacy",
    "window.masks",
    "window.names",
    "window.restart",
    "window.continue",
    "window.degrade",
    "window.recover",
    "window.audit",
];

pub(super) fn exercise(r: &mut Run<'_>, reuse: Reuse) -> Result<()> {
    let control = reuse.control;
    let fixture = reuse.fixture;
    let admission = check(
        r,
        "window.admission",
        "both masked policies need the coded route; readiness echoes them; three malformed lines were refused",
        |run| admission::exercise(run, &fixture),
    )?;
    let online = check(
        r,
        "window.online",
        "online chose one of sixteen masks per range on the visible links and placed every role",
        |run| routed::online(run, &fixture, &control),
    )?;
    let windowed = check(
        r,
        "window.window",
        "window froze the first choice of a rolling nine already sealed ranges",
        |run| routed::window(run, &fixture, &control),
    )?;
    let legacy = check(
        r,
        "window.legacy",
        "a cycle binding kept thirteen fields, a 108-byte marker and counted no window",
        |run| legacy::exercise(run, &fixture, &control),
    )?;
    check(
        r,
        "window.masks",
        "each mask row is exactly its own schedule; the fourteenth key belongs to the masked modes alone",
        |_run| routed::agree(&online, &windowed, &legacy, &control.objects),
    )?;
    check(
        r,
        "window.names",
        "both modes held the same .q42 names, four role files per object and the same shard bytes",
        |_run| routed::names(&online, &windowed, &control.objects),
    )?;
    let rebound = check(
        r,
        "window.restart",
        "a rebound window kept the durable prefix and reset every counter",
        |run| restart::restart(run, &fixture, &windowed),
    )?;
    let continued = check(
        r,
        "window.continue",
        "a rebind without any placement flag inherited the stored window",
        |run| restart::continued(run, &fixture, &windowed),
    )?;
    let degraded = check(
        r,
        "window.degrade",
        "two coded groups were absent; every point verified from the surviving pair",
        |run| degrade::exercise(run, &fixture, &windowed),
    )?;
    let recovered = check(
        r,
        "window.recover",
        "a portable backup restored the sealed history without its external placement",
        |run| recover::exercise(run, &fixture, &windowed),
    )?;
    let observation = check(
        r,
        "window.audit",
        "both mask schedules replayed across four pages without shard reads; restart and recovery agreed",
        |_run| {
            audit::exercise(&audit::Facts {
                control: &control,
                online: &online,
                window: &windowed,
                legacy: &legacy,
                restarted: &rebound,
                continued: &continued,
                statuses: 2,
                degraded: &degraded,
                recovered: &recovered,
                admission: &admission,
            })
        },
    )?;
    r.session.window = Some(observation);
    Ok(())
}
