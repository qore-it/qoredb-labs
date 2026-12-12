use super::*;
use crate::two_unit::checkpoint::MAX_DELTA_BYTES;
use crate::{Error, RecoveryMode, StoreId, StoreInfo};
use std::os::unix::fs::FileExt;

const ID: StoreId = StoreId([7; 16]);

fn info(head: u64) -> StoreInfo {
    StoreInfo {
        store_id: ID,
        head,
        events: head,
        logical_payload_bytes: 0,
        stored_frame_bytes: 0,
        recovery_mode: RecoveryMode::AllocatorSnapshot,
    }
}

fn publication<'a>(
    first: u64,
    offset: u64,
    payload: &'a [u8],
    deltas: [&'a [u8]; 2],
) -> Publication<'a> {
    Publication {
        first,
        offset,
        payload,
        deltas,
        info: info(first),
        anchor: [9; 32],
    }
}

fn created() -> (tempfile::TempDir, std::path::PathBuf, Lane) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("fused");
    let lane = Lane::create(&root, ID).unwrap();
    (tmp, root, lane)
}

fn stamp_of(lane: &Lane, first: u64, copy: usize) -> [u8; STAMP] {
    let mut stamp = [0; STAMP];
    lane.file()
        .read_exact_at(&mut stamp, witness_offset(first, copy))
        .unwrap();
    stamp
}

#[test]
fn layout_constants_place_witnesses_before_the_append_region() {
    assert_eq!(DATA_START, 19 * 4096);
    assert_eq!(WITNESS_READ_BYTES, 18 * 1024);
    assert_eq!(witness_offset(1, 0), 2 * 4096);
    assert_eq!(witness_offset(1, 1), 11 * 4096);
    assert_eq!(witness_offset(9, 0), 4096);
    assert_eq!(witness_offset(9, 1), 10 * 4096);
}

#[test]
fn create_pins_identity_and_bound_length() {
    let (_tmp, root, lane) = created();
    assert_eq!(lane.file().metadata().unwrap().len(), DATA_START);
    let mut page = [0; 4096];
    lane.file().read_exact_at(&mut page, 0).unwrap();
    assert_eq!(&page[..4], b"QFL1");
    assert!(Lane::open(&root, ID).is_ok());
    assert!(matches!(
        Lane::open(&root, StoreId([8; 16])),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn open_refuses_a_lane_truncated_inside_its_layout() {
    let (_tmp, root, lane) = created();
    lane.file().set_len(DATA_START - 1).unwrap();
    assert!(matches!(Lane::open(&root, ID), Err(Error::Corrupt(_))));
}

#[test]
fn singleton_publication_binds_payload_and_one_delta() {
    let (_tmp, root, lane) = created();
    let witness = lane
        .publish(
            0,
            publication(1, DATA_START, b"payload", [b"delta-one", b""]),
        )
        .unwrap();
    assert_eq!(witness.count(), 1);
    assert_eq!(witness.last(), 1);
    assert_eq!(witness.end(), DATA_START + 16);
    assert_eq!(lane.read_body(&witness).unwrap(), &b"payloaddelta-one"[..]);
    assert_eq!(lane.active(0).unwrap(), vec![witness]);
    let stamp = stamp_of(&lane, 1, 0);
    assert!(stamp.starts_with(b"QFW1"));
    assert!(stamp[STAMP - 1] == 0);
    assert_eq!(stamp_of(&lane, 1, 1), stamp);
    drop(lane);
    let reopened = Lane::open(&root, ID).unwrap();
    assert_eq!(reopened.active(0).unwrap(), vec![witness]);
}

#[test]
fn pair_publication_binds_both_deltas() {
    let (_tmp, _root, lane) = created();
    let witness = lane
        .publish(0, publication(2, DATA_START, b"p", [b"aa", b"bbb"]))
        .unwrap();
    assert_eq!(witness.count(), 2);
    assert_eq!(witness.last(), 3);
    assert_eq!(witness.end(), DATA_START + 6);
    assert_eq!(lane.read_body(&witness).unwrap(), &b"paabbb"[..]);
}

#[test]
fn active_is_sorted_and_spans_a_gap() {
    let (_tmp, _root, lane) = created();
    let first = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    let second = lane
        .publish(0, publication(5, first.end(), b"five", [b"b", b""]))
        .unwrap();
    assert_eq!(lane.active(0).unwrap(), vec![first, second]);
}

#[test]
fn publication_outside_the_replay_window_is_refused() {
    let (_tmp, _root, lane) = created();
    let first = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    assert!(matches!(
        lane.publish(0, publication(0, first.end(), b"x", [b"d", b""])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        lane.publish(0, publication(10, first.end(), b"x", [b"d", b""])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        lane.publish(0, publication(8, first.end(), b"x", [b"d", b"e"])),
        Err(Error::Invalid(_))
    ));
    let overrun = Witness {
        first: 8,
        deltas: [1, 1],
        ..first
    };
    lane.file()
        .write_all_at(&encode_stamp(&overrun).unwrap(), witness_offset(8, 0))
        .unwrap();
    assert!(matches!(lane.active(0), Err(Error::Corrupt(_))));
}

#[test]
fn publish_never_rewrites_a_required_slot_or_published_bytes() {
    let (_tmp, _root, lane) = created();
    let first = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    assert!(matches!(
        lane.publish(0, publication(1, first.end(), b"x", [b"d", b""])),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        lane.publish(0, publication(2, DATA_START, b"x", [b"d", b""])),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn retired_slots_may_be_reused() {
    let (_tmp, _root, lane) = created();
    let first = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    let later = lane
        .publish(2, publication(10, first.end(), b"ten", [b"b", b""]))
        .unwrap();
    assert_eq!(later.first % SLOTS, first.first % SLOTS);
    assert_eq!(lane.active(2).unwrap(), vec![later]);
    assert!(matches!(lane.active(0), Err(Error::Corrupt(_))));
}

#[test]
fn disagreeing_copies_are_refused_and_one_bad_copy_survives() {
    let (_tmp, _root, lane) = created();
    let witness = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    let altered = Witness {
        anchor: [1; 32],
        ..witness
    };
    let stamp = encode_stamp(&altered).unwrap();
    lane.file()
        .write_all_at(&stamp, witness_offset(1, 1))
        .unwrap();
    assert!(matches!(lane.active(0), Err(Error::Corrupt(_))));

    let zeros = [0; STAMP];
    lane.file()
        .write_all_at(&zeros, witness_offset(1, 0))
        .unwrap();
    lane.file()
        .write_all_at(&zeros, witness_offset(1, 1))
        .unwrap();
    assert!(lane.active(0).unwrap().is_empty());

    let clean = lane
        .publish(1, publication(2, witness.end(), b"two", [b"b", b""]))
        .unwrap();
    lane.file()
        .write_all_at(&[0xFF; STAMP], witness_offset(2, 1))
        .unwrap();
    assert_eq!(lane.active(1).unwrap(), vec![clean]);
    lane.file()
        .write_all_at(&zeros, witness_offset(2, 0))
        .unwrap();
    assert!(matches!(lane.active(1), Err(Error::Corrupt(_))));
}

#[test]
fn truncated_body_is_refused_while_the_witness_remains() {
    let (_tmp, _root, lane) = created();
    let witness = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    lane.file().set_len(DATA_START).unwrap();
    assert_eq!(lane.active(0).unwrap(), vec![witness]);
    assert!(matches!(lane.read_body(&witness), Err(Error::Corrupt(_))));
}

#[test]
fn stabilize_rewrites_only_the_deficient_copy() {
    let (_tmp, _root, lane) = created();
    let witness = lane
        .publish(0, publication(1, DATA_START, b"one", [b"a", b""]))
        .unwrap();
    lane.file()
        .write_all_at(&[0; STAMP], witness_offset(1, 1))
        .unwrap();
    assert_eq!(
        lane.stabilize(std::slice::from_ref(&witness)).unwrap(),
        2 * STAMP as u64
    );
    let stamp = encode_stamp(&witness).unwrap();
    assert_eq!(stamp_of(&lane, 1, 0), stamp);
    assert_eq!(stamp_of(&lane, 1, 1), stamp);
    assert_eq!(
        lane.stabilize(std::slice::from_ref(&witness)).unwrap(),
        2 * STAMP as u64
    );
    lane.file()
        .write_all_at(&[0; STAMP], witness_offset(1, 0))
        .unwrap();
    lane.file()
        .write_all_at(&[0; STAMP], witness_offset(1, 1))
        .unwrap();
    assert!(matches!(
        lane.stabilize(std::slice::from_ref(&witness)),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn oversized_and_misplaced_publications_are_refused() {
    let (_tmp, _root, lane) = created();
    let big = vec![0; MAX_DELTA_BYTES + 1];
    assert!(matches!(
        lane.publish(0, publication(1, DATA_START, b"", [&big, b""])),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        lane.publish(0, publication(1, DATA_START - 1, b"x", [b"d", b""])),
        Err(Error::Corrupt(_))
    ));
    assert_eq!(lane.file().metadata().unwrap().len(), DATA_START);
}
