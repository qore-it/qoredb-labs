//! A healthy coded backup materializes the shards; the restore carries the same
//! local history, and no shard is rewritten by the backup.
use super::super::super::status;
use super::health::Health;
use super::{Fixture, Host, Result, Run, ensure, evidence, fixture};
use crate::check_store::{
    process::sha256_file,
    runner::support::{self, path_string},
};
use std::path::Path;

pub(super) struct Backup {
    pub answers: u64,
    pub restored_head: u64,
    pub restored_answers: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, live: &Health) -> Result<Backup> {
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-backup")?;
    let server = fixture::host(run, &root, f, &dir, "code-backup.log")?;
    let mut peer = server.connect()?;
    let answers = f.history.capture(&mut peer)?;
    ensure(
        answers.len() == 27,
        "the coded binding did not serve the matched answer set",
    )?;
    server.finish(run)?;

    let before = fixture::marks(&dir)?;
    let work = Path::new(&run.session.work);
    let package = path_string(&work.join("code-backup-package"))?;
    let restored = path_string(&work.join("code-restored"))?;
    let saved = run
        .cmd(vec![
            "backup".into(),
            root,
            package.clone(),
            "--tier-code".into(),
            dir.clone(),
        ])?
        .0;
    let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
    let report = run
        .cmd(vec!["restore".into(), package, restored.clone()])?
        .0;
    let saved = support::backup_report(&saved).map_err(qoredb_goals::GoalError::Invalid)?;
    let verified = support::backup_report(&verified).map_err(qoredb_goals::GoalError::Invalid)?;
    let report = support::backup_report(&report).map_err(qoredb_goals::GoalError::Invalid)?;
    let file = sha256_file(&Path::new(&restored).join("store.qdb"))?;
    ensure(
        saved == verified && verified == report && saved.1 == file.1 && saved.2 == file.0,
        "the coded backup, verify or restore differ",
    )?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&dir)?),
        "a coded backup rewrote a shard",
    )?;
    fixture::verify(f, &dir)?;

    let durable = status::durable(run, &restored, None)?;
    durable.local()?;
    ensure(
        durable.store_id == f.store && durable.head == evidence::SEALED,
        "the coded restore lost the sealed prefix",
    )?;
    let server = Host::plain(run, &restored, f.store, "code-restored.log")?;
    ensure(
        server.ready().tier.is_none(),
        "a coded restore echoed a tier binding",
    )?;
    let mut peer = server.connect()?;
    let restored_answers = f.history.capture(&mut peer)?;
    ensure(
        restored_answers.len() == answers.len(),
        "the restored coded backup changed an answer",
    )?;
    server.finish(run)?;
    Ok(Backup {
        answers: answers.len() as u64,
        restored_head: durable.head,
        restored_answers: restored_answers.len() as u64,
    })
}
