//! The persisted marker: a rebind without the flag inherits the stored policy,
//! the same explicit policy is idempotent and a different one is refused.
use super::modes::Placed;
use super::{Fixture, Result, Run, ensure, fixture};
use crate::bench_server::process::SocketDir;
use crate::check_store::placement::{self, Policy, Reported};
use std::path::Path;

pub(super) struct Inherited {
    pub report: Reported,
    pub statuses: u64,
    pub conflicts: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, cycle: &Placed) -> Result<Inherited> {
    let server = fixture::host(
        run,
        &cycle.root,
        f,
        &cycle.dir,
        &fixture::Launch::policy(fixture::paused()),
        "placement-inherit.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Policy::Cycle.label())
            && server.ready().tier_code == Some(true),
        "a rebind without a placement flag did not inherit the stored cycle",
    )?;
    let mut peer = server.connect()?;
    let report = fixture::report(&mut peer, f.store)?;
    ensure(
        report == cycle.report && report.durable && report.marker_bytes == placement::MARKER_BYTES,
        "the inherited policy did not report the stored layout",
    )?;
    server.finish(run)?;
    let status = fixture::status(run, &cycle.root, &cycle.dir)?;
    ensure(
        status == report,
        "offline code-layout status disagrees with the inherited reply",
    )?;

    let server = fixture::host(
        run,
        &cycle.root,
        f,
        &cycle.dir,
        &fixture::Launch::policy(fixture::paused()).with(Policy::Cycle.label()),
        "placement-idempotent.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Policy::Cycle.label()),
        "a repeated explicit cycle was not accepted",
    )?;
    let mut peer = server.connect()?;
    ensure(
        fixture::report(&mut peer, f.store)? == report,
        "a repeated explicit cycle changed the stored layout",
    )?;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    run.refused(
        vec![
            "serve".into(),
            cycle.root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-code".into(),
            cycle.dir.clone(),
            "--code-placement".into(),
            Policy::Balanced.label().into(),
            "--tier-paused".into(),
        ],
        "code placement conflicts with the external prefix",
    )?;
    ensure(
        !socket.exists(),
        "a conflicting placement published a socket",
    )?;
    drop(sockets);

    // Offline commands read the marker without any placement flag.
    let audit = run
        .cmd(vec![
            "audit".into(),
            cycle.root.clone(),
            "--after".into(),
            "0".into(),
            "--tier-code".into(),
            cycle.dir.clone(),
        ])?
        .0;
    ensure(
        audit["transactions"] == serde_json::json!(placement::RANGES)
            && audit["events"] == serde_json::json!(placement::RANGES)
            && audit.get("next") == Some(&serde_json::Value::Null),
        "the offline audit needed a placement flag or changed the marked history",
    )?;
    ensure(
        fixture::structure(&cycle.dir, f.store, Policy::Cycle)?.transactions == placement::RANGES,
        "the marked placement no longer replays after the audit",
    )?;
    Ok(Inherited {
        report,
        statuses: 1,
        conflicts: 1,
    })
}
