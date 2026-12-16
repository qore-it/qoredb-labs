//! The two scheduled policies on the same objects: the fixed eight-row cycle
//! and online least-loaded rows, each from the model, not the operator.
use super::control::Control;
use super::{Fixture, Result, Run, answers, ensure, expected, fixture, verify};
use crate::check_store::placement::{self, Policy, Reported};

pub(super) struct Placed {
    pub root: String,
    pub dir: String,
    pub report: Reported,
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
    pub answered: u64,
    pub statuses: u64,
}

pub(super) fn cycle(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Placed> {
    place(run, f, control, Policy::Cycle, "placement-cycle")
}

pub(super) fn balanced(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Placed> {
    place(run, f, control, Policy::Balanced, "placement-balanced")
}

fn place(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    policy: Policy,
    name: &str,
) -> Result<Placed> {
    let root = f.copy(run, &format!("{name}-store"))?;
    let dir = fixture::slots(run, name)?;
    let log = format!("{name}.log");
    let server = fixture::host(
        run,
        &root,
        f,
        &dir,
        &fixture::Launch::policy(fixture::policy()).with(policy.label()),
        &log,
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(policy.label()),
        "readiness did not echo the requested placement policy",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_routed(&mut peer, f.store, placement::RANGES)?;
    let report = fixture::report(&mut peer, f.store)?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;

    let structure = fixture::structure(&dir, f.store, policy)?;
    let verified = verify(policy, &control.objects, &dir, &control.dir)?;
    ensure(
        structure.manifest_sha256 == control.manifest
            && structure.object_bytes == control.object_bytes
            && structure.transactions == placement::RANGES
            && structure.ranges == placement::RANGES,
        "the independent placement replay found another object set or slot map",
    )?;
    ensure(
        report == expected(policy, f.store, placement::RANGES, &control.objects, true)?,
        "the scheduled placement disagrees with its independent derivation",
    )?;
    ensure(
        report.durable && report.marker_bytes == placement::MARKER_BYTES,
        "a scheduled placement did not install exactly one durable marker",
    )?;
    ensure(
        verified.names == placement::RANGES && verified.files == 4 * placement::RANGES,
        "a scheduled placement did not hold four role files per object",
    )?;
    ensure(
        verified.bytes == 4 * placement::model::halves(&control.objects)?
            && answered == placement::RANGES,
        "the scheduled shard bytes or answered points disagree",
    )?;
    let status = fixture::status(run, &root, &dir)?;
    ensure(
        status == report,
        "offline code-layout status disagrees with the service reply",
    )?;
    Ok(Placed {
        root,
        dir,
        report,
        names: verified.names,
        files: verified.files,
        bytes: verified.bytes,
        answered,
        statuses: 1,
    })
}

/// The same names and the same bytes: only the slot of each role moved.
pub(super) fn names(control: &Control, cycle: &Placed, balanced: &Placed) -> Result<u64> {
    ensure(
        control.objects.len() as u64 == placement::RANGES
            && cycle.names == balanced.names
            && cycle.files == balanced.files
            && cycle.bytes == balanced.bytes
            && cycle.bytes == 4 * placement::model::halves(&control.objects)?,
        "the two placements differ in names, files or shard bytes",
    )?;
    ensure(
        cycle.report.external_bytes == control.report.external_bytes
            && balanced.report.external_bytes == control.report.external_bytes
            && cycle.report.odd_ranges == balanced.report.odd_ranges
            && cycle.report.external_ranges == control.report.external_ranges,
        "the three placements disagree on the routed objects or their odd count",
    )?;
    Ok(cycle.names)
}
