use super::super::FusedStore;
use super::support;
use crate::Error;

/// Every replacement writes a new generation pack and keeps the older packs:
/// later generations may reference their blocks, so they are not reclaimable.
pub(super) fn rotations_retain_shared_generations() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let mut store = support::seed_rotated(&root);
    let newest = store.state.newest.generation;
    for generation in 0..=newest {
        assert!(
            support::checkpoint_path(&root, generation).is_file(),
            "generation {generation} must be retained after the third replacement"
        );
    }
    let pinned = support::capture_cut(&store, support::SEED);

    let (first, second) = support::pair(60, 61);
    let receipts = store
        .commit_pair(&first, &second)
        .expect("pair before the fourth replacement");
    store.checkpoint().expect("fourth indexed replacement");
    assert_eq!(store.state.newest.generation, 4);
    assert_eq!(store.state.floor().through, 8);
    assert_eq!(store.state.tip, 10);
    assert_eq!(store.recovery_work().replayed_records, 0);
    assert!(
        support::checkpoint_path(&root, 1).is_file(),
        "the newest generation still shares unchanged pages with the first replacement"
    );
    let work = store
        .checkpoint_work()
        .expect("the fourth rotation reports work");
    assert!(work.changed_pages > 0, "the pair changes catalog pages");
    assert_eq!(
        std::fs::metadata(support::checkpoint_path(&root, 4))
            .expect("published generation")
            .len(),
        work.written_bytes,
        "the reported generation bytes must be the file bytes"
    );
    assert_eq!(
        support::capture_cut(&store, support::SEED),
        pinned,
        "replacements must not drop a pinned cut"
    );
    let recovered = support::capture(&store);
    drop(store);

    let mut store =
        FusedStore::open(&root, support::options()).expect("reopen with retained packs");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 4);
    assert_eq!(work.replayed_records, 0);
    assert_eq!(store.info().expect("reopened info").head, 10);
    assert_eq!(
        support::capture(&store),
        recovered,
        "retained packs must reproduce the acknowledged prefix"
    );
    assert_eq!(
        support::capture_cut(&store, support::SEED),
        pinned,
        "the pinned cut must stay exact after reopening"
    );
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("exact retry after reopening"),
        receipts
    );
    println!(
        "indexed rotation evidence: control=retained_generations newest_generation={} older_generation={} pinned_cut={} head={} exact_retry=true",
        work.newest_generation,
        work.checkpoint_generation,
        support::SEED,
        store.info().expect("final info").head
    );
}

/// Two replacements advance the older watermark. A pinned cut below it keeps
/// its reads, the eight-decision replay tail refuses a new pair, and one more
/// replacement admits it again.
pub(super) fn cap_refuses_a_new_pair_at_the_replay_bound() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let mut store = support::seed_rotated(&root);
    let pinned = support::capture_cut(&store, support::SEED / 2);

    let mut receipts = Vec::new();
    for first in [70u64, 72, 74] {
        let (first_request, second_request) = support::pair(first, first + 1);
        receipts.push(
            store
                .commit_pair(&first_request, &second_request)
                .expect("pair before the older-bound cap"),
        );
    }
    let tip = store.state.tip;
    assert_eq!(tip, 14);
    assert_eq!(store.state.floor().through, 6);
    assert_eq!(
        tip - store.state.floor().through,
        8,
        "the tail reaches the bound"
    );
    assert_eq!(
        support::capture_cut(&store, support::SEED / 2),
        pinned,
        "rotations must not drop a pinned cut"
    );

    let (beyond_first, beyond_second) = support::pair(76, 77);
    let error = store
        .commit_pair(&beyond_first, &beyond_second)
        .expect_err("a new pair cannot cross the indexed replay bound");
    assert!(
        matches!(&error, Error::Limit(_)),
        "bound refusal: {error:?}"
    );
    assert_eq!(
        store.state.tip, tip,
        "a refused pair must not advance the tip"
    );
    assert_eq!(
        store.info().expect("post-refusal info").head,
        tip,
        "a refused pair must not advance the head"
    );

    let (retry_first, retry_second) = support::pair(70, 71);
    assert_eq!(
        store
            .commit_pair(&retry_first, &retry_second)
            .expect("exact pair replay at the bound"),
        receipts[0]
    );

    // One replacement advances the older watermark from 6 to 8 and frees the
    // two slots the refused pair needed.
    store.checkpoint().expect("replacement at the bound");
    assert_eq!(store.state.floor().through, 8);
    assert_eq!(store.state.tip, tip);
    let admitted = store
        .commit_pair(&beyond_first, &beyond_second)
        .expect("the rotated older anchor admits a new pair");
    assert_eq!(admitted[0].sequence, tip + 1);
    assert_eq!(admitted[1].sequence, tip + 2);
    assert_eq!(
        support::capture_cut(&store, support::SEED / 2),
        pinned,
        "the replacement must preserve the pinned cut"
    );
    let recovered = support::capture(&store);
    drop(store);

    let mut store = FusedStore::open(&root, support::options()).expect("reopen at the bound");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 4);
    assert_eq!(work.replayed_records, 2);
    assert_eq!(
        support::capture(&store),
        recovered,
        "the admitted pair must replay exactly"
    );
    assert_eq!(
        support::capture_cut(&store, support::SEED / 2),
        pinned,
        "the pinned cut must stay exact after reopening"
    );
    assert_eq!(
        store
            .commit_pair(&beyond_first, &beyond_second)
            .expect("exact retry after reopening"),
        admitted
    );
    println!(
        "indexed control evidence: control=replay_cap older_through=8 bound=8 refused_at_bound=true exact_retry_at_bound=true pinned_cut={} admitted={}..{} replayed={}",
        support::SEED / 2,
        admitted[0].sequence,
        admitted[1].sequence,
        work.replayed_records
    );
}
