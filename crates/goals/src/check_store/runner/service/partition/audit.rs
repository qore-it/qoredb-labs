//! The sealed copy must audit, back up and restore like the matched control.
use super::super::{Host, Result, Run, ensure};
use super::{Fixture, Partition, Status};
use crate::check_store::{
    partition::{self as evidence, HEAD, HOT_ROWS, THROUGH},
    process::sha256_file,
    runner::support,
};
use qoredb_goals::GoalError;
use serde_json::Value;
use std::path::Path;

pub(super) struct Restored {
    pub root: String,
    pub store: [u8; 16],
}

/// The independently observed states recorded in one run.
pub(super) struct Facts<'a> {
    pub sealed: &'a Status,
    pub drain: &'a Status,
    pub oversized: &'a Status,
    pub caps: &'a Status,
    pub parked: &'a Status,
}

fn info(run: &mut Run<'_>, root: &str) -> Result<(Value, support::StoreInfo)> {
    let value = run.cmd(vec!["status".into(), root.into()])?.0;
    let parsed = support::store_info(&value).map_err(GoalError::Invalid)?;
    Ok((value, parsed))
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    policy: &Partition,
    facts: &Facts<'_>,
) -> Result<Restored> {
    let part_audit = run
        .cmd(vec!["audit".into(), f.part.clone(), "--rows=256".into()])?
        .0;
    let base_audit = run
        .cmd(vec!["audit".into(), f.base.clone(), "--rows=256".into()])?
        .0;
    ensure(
        part_audit == base_audit
            && part_audit["transactions"] == HEAD
            && part_audit["events"] == HEAD
            && part_audit["after"] == 0
            && part_audit.get("next") == Some(&Value::Null),
        "sealed and unsealed audits differ",
    )?;
    let (part_value, part_info) = info(run, &f.part)?;
    let (base_value, base_info) = info(run, &f.base)?;
    ensure(
        base_value == part_value
            && base_value["store_id"] == serde_json::json!(f.store)
            && part_info.head == HEAD
            && base_info.head == HEAD
            && part_info.events == base_info.events
            && part_info.logical_payload_bytes == base_info.logical_payload_bytes
            && part_info.stored_frame_bytes == base_info.stored_frame_bytes
            && part_info.stored_frame_bytes == facts.sealed.stored_frame_bytes,
        "sealed status changed head, payload or original frame bytes",
    )?;
    let part_index = run
        .cmd(vec!["index".into(), f.part.clone(), "--status".into()])?
        .0;
    let base_index = run
        .cmd(vec!["index".into(), f.base.clone(), "--status".into()])?
        .0;
    ensure(part_index == base_index, "sealed store changed index state")?;

    let saved = run
        .cmd(vec![
            "backup".into(),
            f.part.clone(),
            f.final_package.clone(),
        ])?
        .0;
    let verified = run.cmd(vec!["verify".into(), f.final_package.clone()])?.0;
    let result = run
        .cmd(vec![
            "restore".into(),
            f.final_package.clone(),
            f.restored.clone(),
        ])?
        .0;
    let saved = support::backup_report(&saved).map_err(GoalError::Invalid)?;
    let verified = support::backup_report(&verified).map_err(GoalError::Invalid)?;
    let result = support::backup_report(&result).map_err(GoalError::Invalid)?;
    let original = sha256_file(&Path::new(&f.part).join("store.qdb"))?;
    let copy = sha256_file(&Path::new(&f.restored).join("store.qdb"))?;
    ensure(
        saved == verified
            && verified == result
            && saved.1 == original.1
            && saved.2 == original.0
            && copy == original,
        "sealed backup, verify or restore differ",
    )?;
    let restored_audit = run
        .cmd(vec![
            "audit".into(),
            f.restored.clone(),
            "--rows=256".into(),
        ])?
        .0;
    ensure(
        restored_audit == part_audit,
        "restored partitioned layout audits differently",
    )?;

    let server = Host::partitioned(run, &f.restored, f.store, policy, "partition-restored.log")?;
    let mut peer = server.connect()?;
    let restored = Status::read(&mut peer)?;
    restored.invariants(policy, f.store)?;
    ensure(
        restored.head == HEAD
            && restored.through == THROUGH
            && restored.hot_rows == HOT_ROWS
            && !restored.pending
            && restored.packed_frame_bytes == facts.sealed.packed_frame_bytes
            && restored.directory_bytes == facts.sealed.directory_bytes
            && restored.stored_frame_bytes == facts.sealed.stored_frame_bytes
            && restored.batches == 0
            && restored.moved_transactions == 0,
        "restored copy lost or extended the sealed prefix",
    )?;
    server.finish(run)?;
    let observation = evidence::Observation {
        rows: policy.rows,
        hot_rows: policy.hot_rows,
        interval_ms: policy.interval_ms,
        head: facts.sealed.head,
        through: facts.sealed.through,
        partitions: facts.sealed.partitions,
        batches: facts.sealed.batches,
        moved_transactions: facts.sealed.moved_transactions,
        moved_bytes: facts.sealed.moved_bytes,
        packed_frame_bytes: facts.sealed.packed_frame_bytes,
        decoded_bytes: facts.sealed.decoded_bytes,
        max_batch_transactions: facts.sealed.max_batch_transactions,
        max_batch_bytes: facts.sealed.max_batch_bytes,
        prepare_us: facts.sealed.prepare_us,
        writer_us: facts.sealed.writer_us,
        max_writer_us: facts.sealed.max_writer_us,
        directory_bytes: facts.sealed.directory_bytes,
        stored_frame_bytes: facts.sealed.stored_frame_bytes,
        baseline_stored_frame_bytes: base_info.stored_frame_bytes,
        baseline_file_bytes: sha256_file(&Path::new(&f.base).join("store.qdb"))?.1,
        partition_file_bytes: original.1,
        sealed_before_kill: facts.parked.through,
        packed_before_kill: facts.parked.packed_frame_bytes,
        resumed_transactions: facts.sealed.moved_transactions,
        restored_through: restored.through,
        restored_packed_frame_bytes: restored.packed_frame_bytes,
        drain_head: facts.drain.head,
        drain_packed_frame_bytes: facts.drain.packed_frame_bytes,
        drain_stored_frame_bytes: facts.drain.stored_frame_bytes,
        oversized_head: facts.oversized.head,
        oversized_through: facts.oversized.through,
        oversized_batches: facts.oversized.batches,
        oversized_max_batch_transactions: facts.oversized.max_batch_transactions,
        oversized_stored_frame_bytes: facts.oversized.stored_frame_bytes,
        oversized_packed_frame_bytes: facts.oversized.packed_frame_bytes,
        caps_head: facts.caps.head,
        caps_through: facts.caps.through,
        caps_moved_transactions: facts.caps.moved_transactions,
        caps_batches: facts.caps.batches,
        caps_max_batch_transactions: facts.caps.max_batch_transactions,
        caps_max_batch_bytes: facts.caps.max_batch_bytes,
        caps_stored_frame_bytes: facts.caps.stored_frame_bytes,
        caps_packed_frame_bytes: facts.caps.packed_frame_bytes,
        caps_directory_bytes: facts.caps.directory_bytes,
    };
    evidence::validate(true, Some(observation))?;
    run.session.partition = Some(observation);
    Ok(Restored {
        root: f.restored.clone(),
        store: f.store,
    })
}
