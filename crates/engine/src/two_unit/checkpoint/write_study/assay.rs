use std::env;
use std::fs;

use serde::Serialize;

use super::super::image::Change;
use super::super::{coalesce, disk, redo};
use super::screen::JOURNAL_MEAN_MAX_BYTES;
use super::{Arm, CheckpointStore, OPTIONS, ROTATE_EVERY, prepare, request, seed};

#[derive(Serialize)]
struct Sample {
    index: u64,
    raw_bytes: usize,
    coalesced_bytes: usize,
    lossless_bytes: usize,
    discarded_write_bytes: usize,
}

fn write_bytes(changes: &[Change]) -> usize {
    changes
        .iter()
        .map(|change| match change {
            Change::Resize(_) => 0,
            Change::Write { bytes, .. } => bytes.len(),
        })
        .sum()
}

#[test]
fn measure_redundant_redo() {
    let full = env::var("QOREDB_CHECKPOINT_REDO_FULL").as_deref() == Ok("1");
    if full && cfg!(debug_assertions) {
        panic!("the redo assay requires a release build");
    }
    let (cold, count) = if full { (1024, 130) } else { (8, 10) };
    let tmp = tempfile::tempdir().unwrap();
    let seed_root = tmp.path().join("seed");
    let root = tmp.path().join("checkpoint");
    let info = seed(&seed_root, cold);
    prepare(Arm::Checkpoint, &seed_root, &root, info);
    let mut store = CheckpointStore::open(&root, OPTIONS).unwrap();
    let mut raw_total = 0;
    let mut coalesced_total = 0;
    let mut lossless_total = 0;
    let mut removed_payload = 0;
    for index in 0..count {
        let previous = store.state.anchor;
        let receipt = store.commit(&request(index)).unwrap();
        assert_eq!(receipt.sequence, info.head + index + 1);
        let tip = store.state.tip;
        let bytes = fs::read(disk::delta_path(&root, tip)).unwrap();
        let mut changes = Vec::new();
        let anchor = redo::decode(&bytes, tip, previous, |change| {
            changes.push(change);
            Ok(())
        })
        .unwrap();
        assert_eq!(anchor, store.state.anchor);
        assert_eq!(redo::encode(tip, previous, &changes).unwrap().bytes, bytes);

        let coalesced = coalesce::coalesce(&changes).unwrap();
        let coalesced_bytes = redo::encode(tip, previous, &coalesced).unwrap().bytes.len();
        let raw_bytes = bytes.len();
        let lossless = redo::lossless(redo::Encoded { bytes, anchor }).unwrap();
        let mut decoded = Vec::new();
        let restored = redo::decode(&lossless.bytes, tip, previous, |change| {
            decoded.push(change);
            Ok(())
        })
        .unwrap();
        assert_eq!(decoded, changes);
        assert_eq!(restored, anchor);
        let sample = Sample {
            index,
            raw_bytes,
            coalesced_bytes,
            lossless_bytes: lossless.bytes.len(),
            discarded_write_bytes: write_bytes(&changes) - write_bytes(&coalesced),
        };
        raw_total += raw_bytes as u64;
        coalesced_total += coalesced_bytes as u64;
        lossless_total += sample.lossless_bytes as u64;
        removed_payload += sample.discarded_write_bytes as u64;
        println!(
            "redo-assay-sample {}",
            serde_json::to_string(&sample).unwrap()
        );
        if (index + 1).is_multiple_of(ROTATE_EVERY) {
            store.checkpoint().unwrap();
        }
    }
    let budget = JOURNAL_MEAN_MAX_BYTES * count;
    let selected = if !full {
        "none"
    } else if coalesced_total <= budget {
        "coalesced"
    } else if lossless_total <= budget {
        "lossless"
    } else {
        "logical"
    };
    println!(
        "redo-assay-decision {}",
        serde_json::json!({
            "cold_transactions": cold, "acks": count, "full": full, "budget_mean_bytes": JOURNAL_MEAN_MAX_BYTES,
            "raw_bytes": raw_total, "coalesced_bytes": coalesced_total, "lossless_bytes": lossless_total,
            "discarded_write_bytes": removed_payload, "selected": selected,
        })
    );
}
