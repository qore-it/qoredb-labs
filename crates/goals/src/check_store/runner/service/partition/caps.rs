//! The two byte bounds and the zero-hot drain, on their own generated stores.
use super::super::{Host, Peer, Result, Run, ensure};
use super::{Partition, Status, fixture};
use crate::check_store::{
    compare::parse_store_id,
    partition::{DECODED_LIMIT, DRAIN_TRANSACTIONS, FAST_MS, STORED_LIMIT},
    runner::support::path_string,
};
use qoredb_goals::GoalError;
use serde_json::json;

fn create(run: &mut Run<'_>, name: &str) -> Result<(String, [u8; 16])> {
    let dir = std::path::PathBuf::from(&run.session.work);
    let root = path_string(&dir.join(name))?;
    let init = run.cmd(vec!["init".into(), root.clone()])?.0;
    let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
    ensure(
        init["info"]["head"] == json!(0) && init["info"]["events"] == json!(0),
        "caps store is not empty",
    )?;
    Ok((root, store))
}

fn incompressible(bytes: usize) -> String {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut text = String::with_capacity(bytes);
    while text.len() < bytes {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        text.push(char::from(b'a' + ((state >> 60) as u8 & 0x0f)));
    }
    text
}

fn compressible(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 8);
    text.push_str("qzcaps ");
    text.push_str(&"z".repeat(bytes));
    text
}

fn verify_prefix(peer: &mut Peer, status: &Status) -> Result<()> {
    let pin = peer.rpc(json!({"op":"pin","branch":"main","at":status.through}))?;
    let audit = peer.rpc(json!({"op":"audit","cut":pin,"after":0}))?;
    ensure(
        pin["sequence"] == status.through
            && audit["transactions"] == status.through
            && audit["decoded_bytes"] == status.decoded_bytes
            && audit.get("next") == Some(&serde_json::Value::Null),
        "moved frames disagree with audited prefix",
    )
}

pub(super) fn drain(run: &mut Run<'_>) -> Result<Status> {
    let (root, store) = create(run, "partition-drain")?;
    let policy = Partition {
        rows: 1,
        hot_rows: 0,
        interval_ms: FAST_MS,
    };
    let server = Host::partitioned(run, &root, store, &policy, "partition-drain.log")?;
    let mut peer = server.connect()?;
    let initial = Status::read(&mut peer)?;
    initial.invariants(&policy, store)?;
    ensure(
        initial.head == 0
            && initial.through == 0
            && initial.stored_frame_bytes == 0
            && initial.packed_frame_bytes == 0
            && initial.directory_bytes == 0,
        "fresh drain store is not empty",
    )?;
    for n in 1..=DRAIN_TRANSACTIONS {
        let (_, receipt) = fixture::write(
            &mut peer,
            store,
            &format!("partition/drain/{n}"),
            "/partition/drain",
            800 + n as i64,
            &format!("qzdrain {n} {}", "x".repeat(64)),
            n,
        )?;
        ensure(
            receipt["sequence"] == json!(n),
            "drain acknowledgement lost its position",
        )?;
    }
    let status = Status::wait(&mut peer, &policy, store, DRAIN_TRANSACTIONS)?;
    ensure(
        status.hot_rows == 0
            && !status.pending
            && status.partitions == DRAIN_TRANSACTIONS
            && status.batches == DRAIN_TRANSACTIONS
            && status.moved_transactions == DRAIN_TRANSACTIONS
            && status.max_batch_transactions == 1
            && status.packed_frame_bytes == status.stored_frame_bytes,
        "zero-hot, one-row sealing did not drain every frame",
    )?;
    let again = Status::read(&mut peer)?;
    ensure(
        again.head == status.head
            && again.packed_frame_bytes == status.packed_frame_bytes
            && again.directory_bytes == status.directory_bytes,
        "directory bytes changed without a write",
    )?;
    verify_prefix(&mut peer, &status)?;
    server.finish(run)?;
    Ok(status)
}

pub(super) fn limits(run: &mut Run<'_>) -> Result<(Status, Status)> {
    let (root, store) = create(run, "partition-oversized")?;
    let policy = Partition {
        rows: 2,
        hot_rows: 0,
        interval_ms: FAST_MS,
    };
    let server = Host::partitioned(run, &root, store, &policy, "partition-oversized.log")?;
    let mut peer = server.connect()?;
    fixture::write(
        &mut peer,
        store,
        "partition/oversized/1",
        "/partition/oversized",
        900,
        &incompressible(256 * 1024),
        1,
    )?;
    fixture::write(
        &mut peer,
        store,
        "partition/oversized/2",
        "/partition/oversized",
        901,
        &format!("qzcaps small {}", "x".repeat(64)),
        2,
    )?;
    let first = Status::wait(&mut peer, &policy, store, 1)?;
    ensure(
        first.batches == 1
            && first.max_batch_transactions == 1
            && first.hot_rows == 1
            && first.moved_transactions == 1
            && !first.pending
            && first.packed_frame_bytes > STORED_LIMIT
            && first.stored_frame_bytes > STORED_LIMIT
            && first.directory_bytes > 0,
        "an oversized stored frame was not sealed as a singleton",
    )?;
    fixture::write(
        &mut peer,
        store,
        "partition/oversized/3",
        "/partition/oversized",
        902,
        &format!("qzcaps small {}", "y".repeat(64)),
        3,
    )?;
    let second = Status::wait(&mut peer, &policy, store, 3)?;
    ensure(
        second.hot_rows == 0
            && !second.pending
            && second.batches == 2
            && second.max_batch_transactions == 2
            && second.moved_transactions == 3
            && second.packed_frame_bytes == second.stored_frame_bytes,
        "the small frames did not follow the oversized singleton",
    )?;
    verify_prefix(&mut peer, &second)?;
    server.finish(run)?;

    let (root, store) = create(run, "partition-decoded")?;
    let policy = Partition {
        rows: 10,
        hot_rows: 0,
        interval_ms: FAST_MS,
    };
    let server = Host::partitioned(run, &root, store, &policy, "partition-decoded.log")?;
    let mut peer = server.connect()?;
    for n in 1..=10u64 {
        fixture::write(
            &mut peer,
            store,
            &format!("partition/decoded/{n}"),
            "/partition/decoded",
            950 + n as i64,
            &compressible(900 * 1024),
            n,
        )?;
    }
    let status = Status::wait(&mut peer, &policy, store, 9)?;
    ensure(
        status.batches == 1
            && status.head == 10
            && status.hot_rows == 1
            && !status.pending
            && status.moved_transactions == status.through
            && status.max_batch_transactions == 9
            && status.stored_frame_bytes <= STORED_LIMIT
            && status.max_batch_bytes > 9 * 900 * 1024
            && status.max_batch_bytes <= DECODED_LIMIT
            && status.packed_frame_bytes > 0
            && status.directory_bytes > 0,
        "the decoded bound did not stop the batch below the configured rows",
    )?;
    verify_prefix(&mut peer, &status)?;
    server.finish(run)?;
    Ok((second, status))
}
