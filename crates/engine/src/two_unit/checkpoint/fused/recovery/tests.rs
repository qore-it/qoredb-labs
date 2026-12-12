use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::super::{FusedStore, lane};
use crate::two_unit::checkpoint::disk;
use crate::{CommitRequest, Error, Mutation, Operation, StoreOptions};

const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};

fn request(index: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("witness-{index}"),
        mutations: vec![Mutation {
            entity: format!("entity-{index}"),
            event_time: None,
            operation: Operation::Put {
                payload: index.to_string(),
            },
        }],
    }
}

fn erase_witness(root: &Path, first: u64) {
    let file = OpenOptions::new()
        .write(true)
        .open(lane::path(root))
        .unwrap();
    for copy in 0..2 {
        file.write_all_at(&[0; 1024], lane::witness_offset(first, copy))
            .unwrap();
    }
    file.sync_all().unwrap();
}

#[test]
fn does_not_treat_a_hole_before_a_later_witness_as_end_of_log() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("fused");
    let mut writer = FusedStore::create(&root, OPTIONS).unwrap();
    writer.commit_pair(&request(1), &request(2)).unwrap();
    writer.commit_pair(&request(3), &request(4)).unwrap();
    drop(writer);

    erase_witness(&root, 1);
    assert!(matches!(
        FusedStore::open(&root, OPTIONS),
        Err(Error::Corrupt("fused witness chain has a gap or overlap"))
    ));
    println!("fused control evidence: both_witnesses_erased=1 later_witness=3 refused=true");
}

#[test]
fn watermark_requires_covered_witness_even_if_the_newest_image_can_open() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("fused");
    let mut writer = FusedStore::create(&root, OPTIONS).unwrap();
    writer.checkpoint().unwrap();
    writer.commit_pair(&request(1), &request(2)).unwrap();
    writer.checkpoint().unwrap();
    let newest = writer.state.newest.generation;
    writer.checkpoint().unwrap();
    assert_eq!(writer.state.newest.generation, newest);
    assert_eq!(writer.state.floor().through, 0);
    drop(writer);

    erase_witness(&root, 1);
    assert!(matches!(
        FusedStore::open(&root, OPTIONS),
        Err(Error::Corrupt(
            "fused witness missing below checkpoint watermark"
        ))
    ));
    fs::remove_file(disk::checkpoint_path(&root, newest)).unwrap();
    assert!(matches!(
        FusedStore::open(&root, OPTIONS),
        Err(Error::Corrupt(
            "fused witness missing below checkpoint watermark"
        ))
    ));
    println!(
        "fused control evidence: both_witnesses_erased=1 watermark=2 refused_with_and_without_newest=true"
    );
}

#[test]
fn retired_redo_is_not_read_but_its_payload_still_serves_exact_retries() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("fused");
    let mut writer = FusedStore::create(&root, OPTIONS).unwrap();
    writer.checkpoint().unwrap();
    let first = writer.commit_pair(&request(1), &request(2)).unwrap();
    let retired = writer.lane.active(0).unwrap().remove(0);
    writer.checkpoint().unwrap();
    let second = writer.commit_pair(&request(3), &request(4)).unwrap();
    writer.checkpoint().unwrap();
    assert_eq!(writer.state.floor().through, 2);
    let newest = writer.state.newest.generation;
    drop(writer);

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lane::path(&root))
        .unwrap();
    let offset = retired.offset + u64::from(retired.payload_bytes);
    let mut byte = [0];
    file.read_exact_at(&mut byte, offset).unwrap();
    byte[0] ^= 0x80;
    file.write_all_at(&byte, offset).unwrap();
    file.sync_all().unwrap();
    fs::remove_file(disk::checkpoint_path(&root, newest)).unwrap();

    let mut writer = FusedStore::open(&root, OPTIONS).unwrap();
    let work = writer.recovery_work();
    assert_eq!(work.checkpoint_generation, newest - 1);
    assert_eq!(work.replayed_records, 2);
    assert_eq!(
        work.verified_lane_bytes,
        lane::WITNESS_READ_BYTES + work.replayed_bytes + 2 * 1024
    );
    assert_eq!(writer.commit_pair(&request(1), &request(2)).unwrap(), first);
    assert_eq!(
        writer.commit_pair(&request(3), &request(4)).unwrap(),
        second
    );
    println!(
        "fused control evidence: retired_redo_corrupt=true replayed={} verified_lane_bytes={} prior_receipts=true",
        work.replayed_records, work.verified_lane_bytes
    );
}
