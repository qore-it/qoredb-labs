//! A partitioned layout must serve with options disabled and keep its prefix.
use super::super::history::Answers;
use super::super::{Host, Result, Run, ensure};
use super::{Partition, Status, audit::Restored, fixture};
use crate::check_store::partition::{HEAD, HOT_ROWS, THROUGH};
use serde_json::json;

pub(super) fn exercise(
    run: &mut Run<'_>,
    restored: &Restored,
    policy: &Partition,
    sealed: &Status,
    answers: &Answers,
) -> Result<()> {
    let server = Host::plain(run, &restored.root, restored.store, "partition-compat.log")?;
    let mut peer = server.connect()?;
    let disabled = Status::read(&mut peer)?;
    ensure(
        disabled.options.is_none()
            && disabled.store_id == restored.store
            && disabled.head == HEAD
            && disabled.through == THROUGH
            && disabled.hot_rows == HOT_ROWS
            && !disabled.pending
            && disabled.partitions == sealed.partitions
            && disabled.packed_frame_bytes == sealed.packed_frame_bytes
            && disabled.directory_bytes == sealed.directory_bytes
            && disabled.stored_frame_bytes == sealed.stored_frame_bytes
            && disabled.batches == 0
            && disabled.moved_transactions == 0,
        "a partitioned layout did not serve with partition options disabled",
    )?;
    answers.compare(&mut peer, HEAD)?;
    fixture::write(
        &mut peer,
        restored.store,
        "partition/compat/19",
        "/partition/a",
        719,
        "qzpart compat item19 yellow",
        19,
    )?;
    ensure(
        Status::read(&mut peer)?.head == 19,
        "a write through the disabled service did not advance the head",
    )?;
    server.finish(run)?;

    let server = Host::partitioned(
        run,
        &restored.root,
        restored.store,
        policy,
        "partition-reseal.log",
    )?;
    let mut peer = server.connect()?;
    let resumed = Status::read(&mut peer)?;
    resumed.invariants(policy, restored.store)?;
    ensure(
        resumed.head == 19
            && resumed.through == THROUGH
            && resumed.packed_frame_bytes == sealed.packed_frame_bytes,
        "re-enabling sealing rewound or extended the prefix",
    )?;
    for n in 20..=21u64 {
        fixture::write(
            &mut peer,
            restored.store,
            &format!("partition/compat/{n}"),
            "/partition/a",
            719 + n as i64,
            &format!("qzpart compat item{n} yellow"),
            n,
        )?;
    }
    let target = THROUGH + policy.rows as u64;
    let status = Status::wait(&mut peer, policy, restored.store, target)?;
    ensure(
        status.head == 21
            && status.hot_rows == HOT_ROWS
            && status.moved_transactions == 3
            && status.batches == 1
            && status.packed_frame_bytes > sealed.packed_frame_bytes
            && status.directory_bytes >= sealed.directory_bytes
            && peer.rpc(json!({"op":"point","cut":{
                "store_id":restored.store,"branch":"main","branch_id":restored.store,"sequence":19},
                "entity":"/partition/a","selector":"latest"}))?["operation"]["payload"]
                == json!("qzpart compat item19 yellow"),
        "resealing after an unpartitioned restart lost a write or the prefix",
    )?;
    server.finish(run)
}
