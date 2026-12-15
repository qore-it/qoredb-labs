//! Portable re-internalized backup and a restore that needs no tier binding.
use super::super::history::Answers;
use super::super::{Host, Result, Run, ensure, invalid};
use super::fixture::Fixture;
use super::recovery::Resumed;
use super::status::{self, Durable};
use crate::check_store::{process::sha256_file, runner::support, tier as evidence};
use serde_json::Value;
use std::path::Path;

pub(super) struct Portable {
    pub durable: Durable,
    pub file_bytes: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    resumed: &Resumed,
    answers: &Answers,
) -> Result<Portable> {
    let saved = run
        .cmd(vec![
            "backup".into(),
            f.root.clone(),
            f.portable_package.clone(),
            "--tier-dir".into(),
            f.dir.clone(),
        ])?
        .0;
    let verified = run
        .cmd(vec!["verify".into(), f.portable_package.clone()])?
        .0;
    let restored_report = run
        .cmd(vec![
            "restore".into(),
            f.portable_package.clone(),
            f.restored.clone(),
        ])?
        .0;
    let saved = support::backup_report(&saved).map_err(|why| invalid(&why))?;
    let verified = support::backup_report(&verified).map_err(|why| invalid(&why))?;
    let result = support::backup_report(&restored_report).map_err(|why| invalid(&why))?;
    let file = sha256_file(&Path::new(&f.restored).join("store.qdb"))?;
    ensure(
        saved == verified
            && verified == result
            && saved.1 == file.1
            && saved.2 == file.0
            && file.1 > 0,
        "portable backup, verify or restore differ",
    )?;

    let info = run.cmd(vec!["status".into(), f.restored.clone()])?.0;
    let base = run.cmd(vec!["status".into(), f.base.clone()])?.0;
    ensure(
        info == base
            && info["head"] == serde_json::json!(evidence::RESUMED_HEAD)
            && info["store_id"] == serde_json::json!(f.store)
            && info["logical_payload_bytes"]
                .as_u64()
                .is_some_and(|n| n > 0)
            && info["stored_frame_bytes"].as_u64().is_some_and(|n| n > 0),
        "the portable restore does not carry the same logical information",
    )?;

    let durable = status::durable(run, &f.restored, None)?;
    durable.local()?;
    ensure(
        durable.store_id == f.store
            && durable.head == resumed.status.head
            && durable.sealed_through == resumed.durable.sealed_through
            && durable.sealed_partitions == resumed.durable.sealed_partitions,
        "the portable restore lost or kept an external prefix",
    )?;
    let sealed = run
        .cmd(vec![
            "status".into(),
            f.restored.clone(),
            "--partitions".into(),
        ])?
        .0;
    ensure(
        sealed["through"] == serde_json::json!(evidence::SEALED)
            && sealed["partitions"] == serde_json::json!(evidence::SEALED_RANGES)
            && sealed["hot_rows"] == serde_json::json!(evidence::RESUMED_HEAD - evidence::SEALED),
        "the portable restore did not retain the sealed single file",
    )?;

    let server = Host::plain(run, &f.restored, f.store, "tier-portable.log")?;
    ensure(
        server.ready().tier.is_none(),
        "a portable restore echoed a tier binding",
    )?;
    let mut peer = server.connect()?;
    let local = peer.rpc(serde_json::json!({"op":"tier"}))?;
    ensure(
        local.get("options") == Some(&Value::Null)
            && local["through"] == serde_json::json!(0)
            && local["partitions"] == serde_json::json!(0)
            && local["sealed_through"] == serde_json::json!(evidence::SEALED),
        "a portable restore reported external placement",
    )?;
    answers.compare(&mut peer, evidence::RESUMED_HEAD)?;
    server.finish(run)?;
    let audit = run
        .cmd(vec![
            "audit".into(),
            f.restored.clone(),
            "--rows=256".into(),
        ])?
        .0;
    let control = run
        .cmd(vec!["audit".into(), f.base.clone(), "--rows=256".into()])?
        .0;
    ensure(
        audit == control,
        "the portable restore audits differently from the single-file control",
    )?;
    Ok(Portable {
        durable,
        file_bytes: file.1,
    })
}
