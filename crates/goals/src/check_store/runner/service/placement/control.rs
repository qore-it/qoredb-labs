//! The digest control: the existing role rotation and digest slots on the same
//! sixteen sealed objects, with no bucket row, no marker and no placement work.
use super::{Fixture, Result, Run, answers, ensure, expected, fixture, objects, verify};
use crate::check_store::placement::{self, Object, Policy, Reported};

pub(crate) struct Control {
    /// The routed store this control inventory was read from.
    pub root: String,
    pub dir: String,
    pub objects: Vec<Object>,
    pub report: Reported,
    /// The control inventory manifest and object bytes every candidate must match.
    pub manifest: String,
    pub object_bytes: u64,
    pub statuses: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Control> {
    let root = f.copy(run, "placement-control-store")?;
    let dir = fixture::slots(run, "placement-control")?;
    let server = fixture::host(
        run,
        &root,
        f,
        &dir,
        &fixture::Launch::policy(fixture::policy()).with(Policy::Digest.label()),
        "placement-control.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Policy::Digest.label()),
        "readiness did not echo the digest control",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_routed(&mut peer, f.store, placement::RANGES)?;
    let report = fixture::report(&mut peer, f.store)?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;

    let inventory = fixture::control_inventory(&dir, f.store)?;
    let objects = objects(&inventory)?;
    ensure(
        objects == placement::seed::objects(f.store)?,
        "routed objects differ from generated transactions",
    )?;
    let control = verify(Policy::Digest, &objects, &dir, &dir)?;
    ensure(
        answered == placement::RANGES
            && control.names == placement::RANGES
            && control.files == 4 * placement::RANGES,
        "the digest control did not route or answer every sealed range",
    )?;
    ensure(
        report == expected(Policy::Digest, f.store, placement::RANGES, &objects, false)?,
        "the digest control reported another placement",
    )?;
    ensure(
        !report.durable
            && report.marker_bytes == 0
            && report.bucket_bytes == [0; placement::model::BUCKETS],
        "the digest control reported a durable marker or a bucket row",
    )?;
    let status = fixture::status(run, &root, &dir)?;
    ensure(
        status == report,
        "offline code-layout status disagrees with the service reply",
    )?;
    ensure(
        control.bytes == 4 * placement::model::halves(&objects)?,
        "the control slot bytes are not four half-shares",
    )?;
    let manifest = inventory.manifest_sha256.clone();
    let object_bytes = inventory.object_bytes;
    Ok(Control {
        root,
        dir,
        objects,
        report,
        manifest,
        object_bytes,
        statuses: 1,
    })
}
