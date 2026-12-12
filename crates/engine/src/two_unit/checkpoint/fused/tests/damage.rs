use super::super::FusedStore;
use super::support;

pub(super) fn missing_lane_fails_closed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let tail = support::prepare_tail(&root);
    assert!(support::lane_path(&root).is_file(), "the lane must exist");
    support::remove_lane(&root).expect("remove the lane");

    let error = support::assert_closed(&root, "missing_lane");
    println!(
        "fused control evidence: control=missing_lane refused=true witness_first={} head={} error={error:?}",
        tail.first, tail.head
    );
}

pub(super) fn truncated_final_body_refuses_before_the_acknowledged_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let tail = support::prepare_tail(&root);
    support::set_len(&root, tail.body_offset).expect("truncate the final body");

    let error = support::assert_closed(&root, "truncated_final_body");
    support::remove_checkpoint(&root, tail.newest).expect("remove the newest checkpoint");
    let fallback = support::assert_closed(&root, "truncated_final_body_older_anchor");
    println!(
        "fused control evidence: control=truncated_final_body witness_first={} body_offset={} body_end={} payload_bytes={} newest_removed={} refused=true older_refused=true error={error:?} fallback={fallback:?}",
        tail.first, tail.body_offset, tail.body_end, tail.payload_bytes, tail.newest
    );
}

pub(super) fn corrupted_final_body_refuses_before_the_acknowledged_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let tail = support::prepare_tail(&root);
    support::flip_byte(&root, tail.body_offset).expect("corrupt the final payload body");

    let error = support::assert_closed(&root, "corrupted_final_body");
    support::remove_checkpoint(&root, tail.newest).expect("remove the newest checkpoint");
    let fallback = support::assert_closed(&root, "corrupted_final_body_older_anchor");
    println!(
        "fused control evidence: control=corrupted_final_body witness_first={} corrupted_offset={} body_end={} newest_removed={} refused=true older_refused=true error={error:?} fallback={fallback:?}",
        tail.first, tail.body_offset, tail.body_end, tail.newest
    );
}

pub(super) fn corrupted_body_digest_refuses_before_the_acknowledged_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let tail = support::prepare_tail(&root);
    let digest_offset = tail.body_end - 1;
    support::flip_byte(&root, digest_offset).expect("corrupt the final body digest");

    let error = support::assert_closed(&root, "corrupted_body_digest");
    println!(
        "fused control evidence: control=corrupted_body_digest witness_first={} corrupted_offset={} body_offset={} body_end={} refused=true error={error:?}",
        tail.first, digest_offset, tail.body_offset, tail.body_end
    );
}

pub(super) fn one_zeroed_witness_copy_recovers_and_still_detects_body_loss() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let tail = support::prepare_tail(&root);
    support::zero_copy(&root, tail.copies[0]).expect("zero the first witness copy");

    let store = FusedStore::open(&root, support::options())
        .expect("one surviving witness copy must recover");
    let work = store.recovery_work();
    assert_eq!(
        support::capture(&store),
        tail.baseline,
        "the surviving copy must bind the whole acknowledged prefix"
    );
    let witnesses = store
        .lane
        .active(store.state.floor().through)
        .expect("recovered witnesses");
    assert!(
        witnesses.iter().any(|witness| witness.first == tail.first),
        "the surviving copy must keep the tail witness active"
    );
    drop(store);

    support::set_len(&root, tail.body_offset).expect("truncate the witnessed body");
    let error = support::assert_closed(&root, "one_copy_body_loss");
    println!(
        "fused control evidence: control=zeroed_witness_copy copy_offsets={}..{} witness_first={} recovered=true replayed={} selected_generation={} body_truncated_refused=true error={error:?}",
        tail.copies[0],
        tail.copies[1],
        tail.first,
        work.replayed_records,
        work.checkpoint_generation
    );
}
