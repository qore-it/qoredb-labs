use super::{CheckpointCrash, CheckpointStore, MAX_RECORDS};
use crate::two_unit::Unit;
use crate::{Error, Selector};

mod bundle;
mod crash;
mod lossless;
mod pair;
mod state;
mod study;
mod support;

#[test]
fn crash_before_tip() {
    crash::commit_crash(
        CheckpointCrash::BeforeTip,
        "two_unit::checkpoint::tests::crash_before_tip",
    );
}

#[test]
fn crash_after_tip() {
    crash::commit_crash(
        CheckpointCrash::AfterTip,
        "two_unit::checkpoint::tests::crash_after_tip",
    );
}

#[test]
fn crash_before_checkpoint() {
    crash::checkpoint_crash(
        CheckpointCrash::BeforeCheckpoint,
        "two_unit::checkpoint::tests::crash_before_checkpoint",
    );
}

#[test]
fn crash_after_checkpoint() {
    crash::checkpoint_crash(
        CheckpointCrash::AfterCheckpoint,
        "two_unit::checkpoint::tests::crash_after_checkpoint",
    );
}

#[test]
fn newest_checkpoint_loss_replays_fixed_tail() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail {
        store,
        cold_head,
        head,
        receipts,
    } = prepared;
    assert_eq!(cold_head, support::SEED_COUNT);
    assert_eq!(head, cold_head + support::TAIL_COMMITS);

    let pre_loss = state::capture(&store, &root);
    assert_eq!(pre_loss.info.head, head);
    assert_eq!(pre_loss.info.logical_payload_bytes, 10);
    assert_eq!(
        pre_loss.packs.len(),
        2,
        "the former and moved pack must coexist"
    );
    assert_eq!(store.recovery_work().replayed_records, 0);
    drop(store);

    let newest = support::checkpoint_path(&root, 1);
    assert!(newest.is_file(), "the newest checkpoint must exist");
    std::fs::remove_file(&newest).expect("remove the newest checkpoint");
    assert!(!newest.exists());
    assert!(
        support::checkpoint_path(&root, 0).is_file(),
        "the older checkpoint must remain"
    );

    let mut store =
        CheckpointStore::open(&root, support::options()).expect("open from the older checkpoint");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 0);
    assert_eq!(
        work.replayed_records,
        support::TAIL_DECISIONS,
        "the fixed tail above the older anchor must replay"
    );
    assert!(work.replayed_bytes > 0, "replay must read journal bytes");
    assert!(work.checkpoint_read_bytes > 0);
    assert_eq!(
        work.checkpoint_file_bytes,
        support::checkpoint_len(&root, 0)
    );

    let recovered = state::capture(&store, &root);
    assert_eq!(
        recovered, pre_loss,
        "same-store pre-loss head, pinned reads, feed, audit and pack placement must be reproduced"
    );

    let cut = store.pin(None).expect("pin recovered head");
    let alpha = support::visible(&store, cut, "tail-alpha", Selector::Latest);
    assert_eq!(support::payload(&alpha), "alpha");
    assert_eq!(alpha.id.transaction, head - 2);
    let tombstone = support::visible(&store, cut, "tail-bravo", Selector::Latest);
    assert!(tombstone.operation.is_deleted());
    assert_eq!(
        tombstone
            .prior_live
            .expect("tombstone prior live")
            .transaction,
        head - 1
    );
    let older = store.pin(Some(cold_head)).expect("pin cold cut");
    assert!(
        support::visible(&store, older, "cold-a-000000", Selector::Latest)
            .id
            .transaction
            == 1
    );

    assert_eq!(
        store
            .commit(&support::tail_alpha())
            .expect("alpha replay receipt"),
        receipts[0]
    );
    assert_eq!(
        store
            .commit(&support::tail_bravo())
            .expect("bravo replay receipt"),
        receipts[1]
    );
    assert_eq!(
        store
            .commit(&support::tail_tombstone())
            .expect("tombstone replay receipt"),
        receipts[2]
    );

    let feed = state::feed_rows(&store, cut);
    assert_eq!(feed.len() as u64, head, "one feed row per decision");
    let ids: Vec<&str> = feed.iter().map(|row| row.1.as_str()).collect();
    for id in ["tail-alpha", "tail-bravo", "tail-tombstone"] {
        assert!(ids.contains(&id), "feed lost replay request ID {id}");
    }
    assert_eq!(feed.last().expect("last feed row").0, head);

    assert!(
        !store.seal(2, 9, Unit::Odd).expect("seal after replay"),
        "the sealed cold range must survive replay"
    );
    assert!(
        !store.relocate(3, Unit::Odd).expect("relocate after replay"),
        "the packed-unit move must survive replay"
    );
    assert_eq!(support::pack_files(&root), pre_loss.packs);

    let reference = support::reference(&tmp.path().join("reference"), support::SEED_COUNT);
    state::assert_against_reference(&store, &reference, head);
    println!(
        "checkpoint loss evidence: older_generation=0 newest_removed=1 replayed_records={} replayed_bytes={} checkpoint_read_bytes={} head={} packs={}",
        work.replayed_records,
        work.replayed_bytes,
        work.checkpoint_read_bytes,
        store.info().expect("final info").head,
        pre_loss.packs.len()
    );
}

#[test]
fn missing_required_delta_refuses_while_newest_checkpoint_missing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let head = prepared.head;
    drop(prepared.store);

    let newest = support::checkpoint_path(&root, 1);
    assert!(newest.is_file());
    std::fs::remove_file(&newest).expect("remove the newest checkpoint");

    let deltas = support::delta_paths(&root, head);
    assert!(
        !deltas.is_empty(),
        "the journal must still hold the tail needed by generation zero"
    );
    let required = deltas[deltas.len() / 2].clone();
    std::fs::remove_file(&required).expect("remove one required delta");
    assert!(!required.exists());

    let error = match CheckpointStore::open(&root, support::options()) {
        Ok(_) => panic!("a gap in the required tail must refuse readiness"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        Error::Corrupt("required catalog delta is missing")
    ));
    println!(
        "checkpoint control evidence: control=missing_delta newest=missing deltas={} error={error:?}",
        deltas.len()
    );
}

#[test]
fn damaged_newest_header_uses_the_older_checkpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let expected = state::capture(&prepared.store, &root);
    drop(prepared.store);
    let newest = support::checkpoint_path(&root, 1);
    let mut bytes = std::fs::read(&newest).unwrap();
    bytes[0] ^= 1;
    std::fs::write(newest, bytes).unwrap();

    let store = CheckpointStore::open(&root, support::options()).unwrap();
    let work = store.recovery_work();
    assert_eq!(work.newest_generation, 1);
    assert_eq!(work.checkpoint_generation, 0);
    assert_eq!(work.replayed_records, support::TAIL_DECISIONS);
    assert_eq!(state::capture(&store, &root), expected);
    println!("checkpoint control evidence: control=corrupt_newest_header older=selected");
}

#[test]
fn damaged_required_delta_refuses_when_newest_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    drop(prepared.store);
    std::fs::remove_file(support::checkpoint_path(&root, 1)).unwrap();
    let delta = support::delta_path(&root, 2);
    let mut bytes = std::fs::read(&delta).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(delta, &bytes).unwrap();
    assert!(matches!(
        CheckpointStore::open(&root, support::options()),
        Err(Error::Corrupt("checkpoint record digest mismatch"))
    ));
    println!("checkpoint control evidence: control=damaged_delta newest=missing refused=true");
}

#[test]
fn corrupted_checkpoint_header_refuses_while_newest_checkpoint_missing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    drop(prepared.store);

    let newest = support::checkpoint_path(&root, 1);
    assert!(newest.is_file());
    std::fs::remove_file(&newest).expect("remove the newest checkpoint");

    let oldest = support::checkpoint_path(&root, 0);
    assert!(oldest.is_file(), "the only remaining checkpoint must exist");
    let mut bytes = std::fs::read(&oldest).expect("read the surviving checkpoint");
    assert!(!bytes.is_empty());
    bytes[0] ^= 0xff;
    std::fs::write(&oldest, &bytes).expect("damage the surviving checkpoint header");

    let error = match CheckpointStore::open(&root, support::options()) {
        Ok(_) => panic!("a damaged checkpoint header must refuse readiness"),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        Error::Corrupt("no usable catalog checkpoint")
    ));
    println!(
        "checkpoint control evidence: control=corrupt_header newest=missing generation=0 error={error:?}"
    );
}

#[test]
fn tail_cap_counts_from_oldest_generation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store = support::seed(&root, support::SEED_COUNT);
    let base = store.info().expect("seeded info").head;
    assert_eq!(base, support::SEED_COUNT);
    assert_eq!(store.recovery_work().checkpoint_generation, 0);

    let mut receipts = Vec::new();
    for index in 0..MAX_RECORDS {
        receipts.push(
            store
                .commit(&support::cap_request(index))
                .expect("records up to the cap are admitted"),
        );
    }
    assert_eq!(store.info().expect("cap info").head, base + MAX_RECORDS);
    store.checkpoint().expect("publish the newest checkpoint");
    drop(store);

    let mut store =
        CheckpointStore::open(&root, support::options()).expect("reopen after the cap checkpoint");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 1);
    assert_eq!(work.newest_generation, 1);
    assert_eq!(
        work.replayed_records, 0,
        "the newest checkpoint already covers the exhausted tail"
    );

    let last = usize::try_from(MAX_RECORDS - 1).expect("cap fits usize");
    let retry = store
        .commit(&support::cap_request(MAX_RECORDS - 1))
        .expect("an exact retry at the cap stays admitted");
    assert_eq!(retry, receipts[last], "the retry must keep its receipt");

    let before = store.info().expect("pre-refusal info");
    let error = store
        .commit(&support::cap_request(MAX_RECORDS))
        .expect_err("the older-generation cap must refuse the ninth record");
    assert_eq!(
        store.info().expect("post-refusal info"),
        before,
        "a refused decision must not advance the head"
    );
    assert!(
        store.commit(&support::cap_request(MAX_RECORDS)).is_err(),
        "a refused decision must stay refused before rotation"
    );

    store
        .checkpoint()
        .expect("rotation advances the older anchor");
    drop(store);

    let mut store =
        CheckpointStore::open(&root, support::options()).expect("reopen after rotation");
    let rotated = store.recovery_work();
    assert_eq!(rotated.checkpoint_generation, 2);
    assert_eq!(rotated.newest_generation, 2);
    assert_eq!(rotated.replayed_records, 0);
    let receipt = store
        .commit(&support::cap_request(MAX_RECORDS))
        .expect("rotation admits the record that the older cap refused");
    assert_eq!(receipt.sequence, base + MAX_RECORDS + 1);
    assert_eq!(
        store.info().expect("admitted info").head,
        base + MAX_RECORDS + 1
    );
    println!(
        "checkpoint cap evidence: oldest_generation=0 cap={MAX_RECORDS} newest_replayed=0 refused={error:?} rotating_generation=2 admitted_sequence={}",
        receipt.sequence
    );
}
