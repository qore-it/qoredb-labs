//! A verified backup and restore of the grouped store: the sealed history comes
//! back portable with every answer, and the grouped files stay intact.
use super::{Fixture, RANGES, Result, Run, answers, ensure, layout::Placed, tools};
use crate::check_store::extent::Layout;
use crate::check_store::runner::support;

pub(super) struct Restored {
    pub layout: Layout,
    pub answered: u64,
    pub names: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, placed: &Placed) -> Result<Restored> {
    let work = std::path::Path::new(&run.session.work);
    let package = support::path_string(&work.join("extent-package"))?;
    let restored = support::path_string(&work.join("extent-restored"))?;
    let backup = run
        .cmd(vec![
            "backup".into(),
            placed.root.clone(),
            package.clone(),
            "--tier-code".into(),
            placed.dir.clone(),
        ])?
        .0;
    ensure(
        backup["sha256"].as_str().is_some_and(|sha| sha.len() == 64),
        "the grouped backup is not a verified package",
    )?;
    let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
    ensure(
        verified == backup,
        "the grouped package did not verify against its own report",
    )?;
    let restored_report = run
        .cmd(vec!["restore".into(), package, restored.clone()])?
        .0;
    ensure(
        restored_report == backup,
        "the restored store differs from its verified package",
    )?;

    let server = crate::check_store::runner::service::Host::plain(
        run,
        &restored,
        f.store,
        "extent-restored.log",
    )?;
    let mut peer = server.connect()?;
    let layout = tools::layout_of(&mut peer, f.store, 0)?;
    ensure(
        layout.width == 0
            && !layout.durable
            && layout.extents == 0
            && layout.files == 0
            && layout.external_through == 0
            && layout.external_ranges == 0
            && layout.marker_bytes == 0
            && layout.reference_bytes == 0,
        "a portable restore kept the external grouped layout",
    )?;
    let answered = answers(&mut peer, f)?;
    ensure(
        answered == RANGES,
        "the portable restore changed the grouped answers",
    )?;
    server.finish(run)?;
    let audit = run
        .cmd(vec!["audit".into(), restored, "--after".into(), "0".into()])?
        .0;
    ensure(
        audit["transactions"] == serde_json::json!(RANGES)
            && audit["events"] == serde_json::json!(RANGES)
            && audit.get("next") == Some(&serde_json::Value::Null),
        "the restored grouped store changed its history",
    )?;
    let walked = tools::walk(&placed.dir)?;
    ensure(
        walked.files() == placed.layout.files && walked.total() == placed.layout.coded_bytes,
        "the backup or restore changed the grouped files",
    )?;
    Ok(Restored {
        layout,
        answered,
        names: walked.files(),
    })
}
