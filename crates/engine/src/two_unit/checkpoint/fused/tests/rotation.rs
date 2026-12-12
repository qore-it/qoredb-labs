use super::super::FusedStore;
use super::support::{self, View};
use crate::Error;

/// Two replacements advance the older watermark. A pinned cut below it must
/// keep its reads, and the eight-decision replay bound must refuse a new pair
/// while exact retries stay replayable.
pub(super) fn two_rotations_preserve_the_pinned_cut_and_bound_a_new_pair() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let mut store = support::seed_rotated(&root);
    let pinned = support::capture_cut(View::Fused(&store), support::SEED / 2);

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
        "the replay tail reaches the older-checkpoint bound"
    );
    assert_eq!(
        support::capture_cut(View::Fused(&store), support::SEED / 2),
        pinned,
        "rotations must not drop a pinned cut below the watermark"
    );

    let lane_before = support::lane_len(&root);
    let (beyond_first, beyond_second) = support::pair(76, 77);
    let error = store
        .commit_pair(&beyond_first, &beyond_second)
        .expect_err("a new pair cannot cross the eight-decision bound");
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
    assert_eq!(
        support::lane_len(&root),
        lane_before,
        "a refused pair must not stage lane bytes"
    );

    let (retry_first, retry_second) = support::pair(70, 71);
    assert_eq!(
        store
            .commit_pair(&retry_first, &retry_second)
            .expect("exact pair replay at the bound"),
        receipts[0]
    );
    assert_eq!(
        store
            .commit(&retry_first)
            .expect("exact first retry at the bound"),
        receipts[0][0]
    );
    assert_eq!(
        store
            .commit(&retry_second)
            .expect("exact second retry at the bound"),
        receipts[0][1]
    );
    assert_eq!(store.state.tip, tip);

    // One replacement advances the older watermark from 6 to 8, freeing the
    // two replay slots that the refused pair needed.
    store.checkpoint().expect("fourth replacement");
    assert_eq!(store.state.floor().through, 8);
    let older_through = store.state.floor().through;
    assert_eq!(store.state.tip, tip);
    let admitted = store
        .commit_pair(&beyond_first, &beyond_second)
        .expect("the rotated older anchor admits a new pair");
    assert_eq!(admitted[0].sequence, tip + 1);
    assert_eq!(admitted[1].sequence, tip + 2);
    assert_eq!(
        support::capture_cut(View::Fused(&store), support::SEED / 2),
        pinned,
        "the replacements must preserve the pinned cut"
    );
    let recovered = support::capture(&store);
    drop(store);

    let mut store = FusedStore::open(&root, support::options()).expect("reopen after rotations");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 4);
    assert_eq!(work.replayed_records, 2);
    assert_eq!(support::capture(&store), recovered);
    assert_eq!(
        support::capture_cut(View::Fused(&store), support::SEED / 2),
        pinned
    );
    assert_eq!(
        store
            .commit_pair(&beyond_first, &beyond_second)
            .expect("exact retry after rotations"),
        admitted
    );
    println!(
        "fused control evidence: control=rotation replacements=4 older_generation=3 older_through={} bound=8 used_before={} refused_at_bound=true exact_retry=true pinned_cut={} admitted={}..{} replayed={}",
        older_through,
        tip - 6,
        support::SEED / 2,
        admitted[0].sequence,
        admitted[1].sequence,
        work.replayed_records
    );
}

/// Losing the newest replacement must reopen the older anchor and reproduce
/// the same acknowledged prefix from the retained lane bodies.
pub(super) fn removing_the_newest_checkpoint_reopens_the_older_prefix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let mut store = support::seed_rotated(&root);
    let (first, second) = support::pair(50, 51);
    let paired = store
        .commit_pair(&first, &second)
        .expect("tail pair above the newest replacement");
    let head = store.info().expect("tail info").head;
    assert_eq!(head, 10);
    let collapsed = support::capture(&store);
    let old_cut = support::capture_cut(View::Fused(&store), support::SEED / 2);
    let newest = store.state.newest.generation;
    assert_eq!(newest, 3);
    drop(store);

    support::remove_checkpoint(&root, newest).expect("remove the newest replacement");
    let mut store =
        FusedStore::open(&root, support::options()).expect("open from the older replacement");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 2);
    assert!(work.newest_generation > work.checkpoint_generation);
    assert_eq!(
        work.replayed_records, 4,
        "the retained pairs replay above the older anchor"
    );
    assert_eq!(store.info().expect("fallback info").head, head);
    assert_eq!(
        support::capture(&store),
        collapsed,
        "the whole acknowledged prefix must be reproduced"
    );
    assert_eq!(
        support::capture_cut(View::Fused(&store), support::SEED / 2),
        old_cut
    );
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("exact pair retry from the older anchor"),
        paired
    );
    println!(
        "fused control evidence: control=newest_checkpoint_loss removed_generation={} selected_generation={} newest_generation={} replayed={} head={} pinned_cut={} prefix_matches=true exact_retry=true",
        newest,
        work.checkpoint_generation,
        work.newest_generation,
        work.replayed_records,
        head,
        support::SEED / 2
    );
}
