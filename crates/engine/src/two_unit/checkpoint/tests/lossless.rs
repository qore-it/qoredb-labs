use super::super::{CheckpointCrash, CheckpointStore, JournalEncoding};
use super::{crash, state, support};
use crate::Error;

#[test]
fn lossless_tip_before_publish() {
    crash::with_encoding(
        CheckpointCrash::BeforeTip,
        "two_unit::checkpoint::tests::lossless::lossless_tip_before_publish",
        JournalEncoding::Lossless,
    );
}

#[test]
fn lossless_tip_after_publish() {
    crash::with_encoding(
        CheckpointCrash::AfterTip,
        "two_unit::checkpoint::tests::lossless::lossless_tip_after_publish",
        JournalEncoding::Lossless,
    );
}

#[test]
fn lossless_checkpoint_before_publish() {
    crash::with_encoding(
        CheckpointCrash::BeforeCheckpoint,
        "two_unit::checkpoint::tests::lossless::lossless_checkpoint_before_publish",
        JournalEncoding::Lossless,
    );
}

#[test]
fn lossless_checkpoint_after_publish() {
    crash::with_encoding(
        CheckpointCrash::AfterCheckpoint,
        "two_unit::checkpoint::tests::lossless::lossless_checkpoint_after_publish",
        JournalEncoding::Lossless,
    );
}

#[test]
fn mixed_chain_recovers_packed_state_and_refuses_damaged_envelope() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("mixed");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let mut store = prepared.store;
    let append = support::cap_request(99);
    store.set_journal_encoding(JournalEncoding::Lossless);
    let receipt = store.commit(&append).unwrap();
    let expected = state::capture(&store, &root);
    drop(store);

    let raw = std::fs::read(support::delta_path(&root, 1)).unwrap();
    assert!(raw.starts_with(b"QCD1"));
    let path = support::delta_path(&root, support::TAIL_DECISIONS + 1);
    let mut packed = std::fs::read(&path).unwrap();
    assert!(crate::frame::declared_size(&packed).unwrap() > packed.len());
    std::fs::remove_file(support::checkpoint_path(&root, 1)).unwrap();
    let mut store = CheckpointStore::open(&root, support::options()).unwrap();
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 0);
    assert_eq!(work.replayed_records, support::TAIL_DECISIONS + 1);
    assert_eq!(state::capture(&store, &root), expected);
    assert_eq!(store.commit(&append).unwrap(), receipt);
    drop(store);

    let middle = packed.len() / 2;
    packed[middle] ^= 1;
    std::fs::write(&path, &packed).unwrap();
    assert!(matches!(
        CheckpointStore::open(&root, support::options()),
        Err(Error::Corrupt(_))
    ));
    println!(
        "redo-lossless evidence: mixed_replay_records={} pack_move_preserved=true receipt_stable=true damaged_envelope_refused=true",
        work.replayed_records
    );
}
