//! A portable backup materializes the checked proofs; the restore needs no tier.
use super::super::super::{Host, Result, Run, ensure};
use super::backfill::Filled;
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::TIER_READ_WHOLE;
use crate::check_store::{
    process::sha256_file,
    runner::support::{self, path_string},
    tier as evidence,
};
use std::path::Path;

pub(super) struct Portable {
    pub file_bytes: u64,
    pub head: u64,
    pub points: u64,
    pub reads: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, filled: &Filled) -> Result<Portable> {
    let (root, dir) = fresh(run, &filled.root, &filled.dir, "tierread-portable")?;
    let package = path_string(&Path::new(&run.session.work).join("tierread-portable-package"))?;
    let saved = run
        .cmd(vec![
            "backup".into(),
            root,
            package.clone(),
            "--tier-dir".into(),
            dir,
        ])?
        .0;
    let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
    let restored = path_string(&Path::new(&run.session.work).join("tierread-restored"))?;
    let report = run
        .cmd(vec!["restore".into(), package.clone(), restored.clone()])?
        .0;
    let saved = support::backup_report(&saved).map_err(qoredb_goals::GoalError::Invalid)?;
    let verified = support::backup_report(&verified).map_err(qoredb_goals::GoalError::Invalid)?;
    let report = support::backup_report(&report).map_err(qoredb_goals::GoalError::Invalid)?;
    let file = sha256_file(&Path::new(&restored).join("store.qdb"))?;
    ensure(
        saved == verified && verified == report && saved.1 == file.1 && saved.2 == file.0,
        "the portable backup, verify or restore differ",
    )?;

    let durable = super::super::status::durable(run, &restored, None)?;
    durable.local()?;
    ensure(
        durable.store_id == f.store
            && durable.head == evidence::SEALED
            && durable.sealed_through == evidence::SEALED,
        "the portable restore lost the sealed prefix",
    )?;

    let server = Host::plain(run, &restored, f.store, "read-portable.log")?;
    ensure(
        server.ready().tier.is_none(),
        "a portable restore echoed a tier binding",
    )?;
    let mut peer = server.connect()?;
    let local = Status::read(&mut peer)?;
    ensure(
        local.mode == TIER_READ_WHOLE
            && local.external_through == 0
            && local.through == 0
            && local.ranges == 0
            && local.proof_bytes == 0
            && local.frame_reads == 0
            && local.whole_reads == 0,
        "the portable restore kept external frame accounting",
    )?;
    let mut restored_points = 0u64;
    for at in [evidence::FIRST, 6, 9, evidence::SEALED] {
        let cut = f.history.view.cut(at);
        for key in ["a", "b", "c"] {
            let probe = status::point(&cut, &format!("/tierread/{key}"));
            let expected = f.history.expected(&probe)?;
            ensure(
                peer.rpc(probe)? == expected,
                "a restored local point differs from replay",
            )?;
            restored_points += 1;
        }
    }
    let stopped = Status::read(&mut peer)?;
    ensure(
        stopped.frame_reads == 0 && stopped.whole_reads == 0,
        "a restored local read was counted as external",
    )?;
    server.finish(run)?;
    Ok(Portable {
        file_bytes: file.1,
        head: durable.head,
        points: restored_points,
        reads: stopped.whole_reads.saturating_add(stopped.frame_reads),
    })
}
