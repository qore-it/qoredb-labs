use super::super::FusedStore;
use super::support::{self, View};

/// Publishes one decision on each payload route and a pair that carries both,
/// then compares pinned reads with the one-file engine.
pub(super) fn publication_matches_the_reference_on_both_routes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let reference_root = tmp.path().join("reference");
    let mut store = support::seed_rotated(&root);
    assert_eq!(store.info().expect("seeded info").head, 8);

    let old = support::capture_cut(View::Fused(&store), support::SEED + 4);
    let even = support::even_request(50);
    let odd = support::odd_request(51);
    let single_even = store.commit(&even).expect("even-route decision");
    let single_odd = store.commit(&odd).expect("odd-route decision");
    let (first, second) = support::pair(52, 53);
    let paired = store
        .commit_pair(&first, &second)
        .expect("pair carries both routes");
    assert_eq!(single_even.sequence, support::SEED + 5);
    assert_eq!(single_odd.sequence, support::SEED + 6);
    assert_eq!(paired[0].sequence, support::SEED + 7);
    assert_eq!(paired[1].sequence, support::SEED + 8);
    let head = store.info().expect("published info").head;
    assert_eq!(head, support::SEED + 8);
    let new = support::capture_cut(View::Fused(&store), head);
    assert_eq!(
        old.range.len(),
        8,
        "eight entities are visible before the new publication"
    );
    assert_eq!(new.range.len(), 12, "both routes add two entities each");
    assert_eq!(old.feed.len() as u64, support::SEED + 4);
    assert_eq!(new.feed.len() as u64, head);

    let floor = store.state.floor().through;
    assert_eq!(floor, 6);
    let witnesses = store.lane.active(floor).expect("published witnesses");
    assert_eq!(
        witnesses.len(),
        4,
        "the retained pair and three publications"
    );
    let pair_witness = witnesses
        .iter()
        .find(|witness| witness.first == support::SEED + 7)
        .expect("the pair publication must be witnessed");
    assert_eq!(
        pair_witness.count(),
        2,
        "one witness binds both pair decisions"
    );
    assert_eq!(pair_witness.last(), support::SEED + 8);
    assert_eq!(
        pair_witness.info.head, head,
        "the witness binds the resulting catalog head"
    );
    assert_eq!(
        pair_witness.anchor, store.state.anchor,
        "the witness binds the resulting catalog digest"
    );
    assert!(
        pair_witness.payload_bytes > 0,
        "the pair body must carry both payload slices"
    );
    assert!(support::lane_path(&root).is_file());

    let mut reference = support::seeded_reference(&reference_root);
    for request in [&even, &odd, &first, &second] {
        reference
            .commit(request)
            .expect("reference decision in publication order");
    }
    support::assert_info_matches(
        &store.info().expect("fused info"),
        &reference.info().expect("reference info"),
    );
    assert_eq!(
        old,
        support::capture_cut(View::Reference(&reference), support::SEED + 4),
        "the pinned pre-publication cut must match the reference"
    );
    assert_eq!(
        new,
        support::capture_cut(View::Reference(&reference), head),
        "the pinned post-publication cut must match the reference"
    );

    assert_eq!(store.commit(&even).expect("even exact retry"), single_even);
    assert_eq!(store.commit(&odd).expect("odd exact retry"), single_odd);
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("paired exact retry"),
        paired
    );
    assert_eq!(store.info().expect("stable info").head, head);
    let recovered = support::capture(&store);
    drop(store);

    let mut store = FusedStore::open(&root, support::options()).expect("reopen the fused store");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 3);
    assert_eq!(
        work.replayed_records, 4,
        "four publications replay above the newest replacement"
    );
    assert_eq!(support::capture(&store), recovered);
    assert_eq!(
        support::capture_cut(View::Fused(&store), support::SEED + 4),
        old,
        "the old pinned cut must survive replay"
    );
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("paired retry after reopen"),
        paired
    );
    println!(
        "fused control evidence: control=publication routes=even+odd single={}..{} pair={}..{} head={} witnesses={} witness_first={} witness_count={} witness_last={} witness_head={} witness_anchor_matches=true replayed={} reference_head={} exact_retries=true",
        single_even.sequence,
        single_odd.sequence,
        paired[0].sequence,
        paired[1].sequence,
        head,
        witnesses.len(),
        pair_witness.first,
        pair_witness.count(),
        pair_witness.last(),
        pair_witness.info.head,
        work.replayed_records,
        reference.info().expect("final reference info").head
    );
}
