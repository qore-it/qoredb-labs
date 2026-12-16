//! Persisted policy: the marker, its inheritance and its refusals.
use super::*;
use crate::support::*;
use qoredb::{CodePlacement, TierReadMode};

/// The first transfer under a new policy installs one marker; every later
/// handle inherits it and continues the same selection.
#[test]
fn a_coded_prefix_installs_one_marker_and_restarts_inherit_it() {
    let dir = sample(32);
    let root = dir.path();
    let mut server = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let first = placement(&mut c);
    assert_eq!(first.mode, CodePlacement::Cycle);
    assert!(first.durable);
    assert_eq!(first.marker, 108, "one durable marker for the coded policy");
    let sealed = physical(root);
    assert_eq!(sealed.rows(), [1; SLOTS]);
    let cut = c.pin("main", None).unwrap();
    let answers_at_eight = answers(&mut c, &cut);
    server.stop();

    // Requiring the persisted policy again changes neither bytes nor answers.
    let store = open(root, Some(CodePlacement::Cycle)).unwrap();
    assert_eq!(
        status(store.code_placement().unwrap()).mode,
        CodePlacement::Cycle
    );
    drop(store);

    // Omitting the mode after the first transfer inherits the persisted policy.
    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    let rebound = placement(&mut c);
    assert_eq!(
        (rebound.mode, rebound.durable, rebound.marker),
        (CodePlacement::Cycle, true, 108)
    );
    assert_eq!((rebound.through, rebound.ranges), (32, 8));
    assert_eq!(rebound.buckets, first.buckets, "the marker kept its rows");
    assert_eq!(rebound.slots, first.slots, "the marker kept its positions");
    let code = c.tier_code().unwrap();
    assert_eq!((code.created, code.written_bytes), (0, 0));
    assert_eq!(answers(&mut c, &cut), answers_at_eight);

    // Growth continues the eight-row series instead of restarting it.
    for index in 32..40 {
        commit(&mut c, index);
    }
    ready(&mut c, 40);
    let grown = placement(&mut c);
    assert_eq!(grown.mode, CodePlacement::Cycle);
    assert_eq!(physical(root).rows(), [2, 2, 1, 1, 1, 1, 1, 1]);
    resumed.stop();

    let store = open(root, None).unwrap();
    let offline = status(store.code_placement().unwrap());
    assert_eq!(
        (offline.mode, offline.durable, offline.marker),
        (CodePlacement::Cycle, true, 108)
    );
    assert_eq!((offline.through, offline.ranges), (40, 10));
}

/// Least-loaded rows keep their accumulated totals across a restart: the four
/// ranges sealed after the restart take the four rows the first four left free.
#[test]
fn balanced_selection_resumes_the_accumulated_rows() {
    let dir = sample(16);
    let root = dir.path();
    let mut server = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Whole),
    )
    .unwrap();
    let mut c = server.client();
    ready(&mut c, 16);
    let partial = placement(&mut c);
    assert_eq!((partial.through, partial.ranges), (16, 4));
    assert_eq!(partial.mode, CodePlacement::Balanced);
    assert!(partial.buckets[..4].iter().all(|bytes| *bytes > 0));
    assert_eq!(partial.buckets[4..], [0; 4], "four rows still empty");
    server.stop();

    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    let inherited = placement(&mut c);
    assert_eq!(inherited.mode, CodePlacement::Balanced);
    assert_eq!(
        inherited.buckets, partial.buckets,
        "rows survived the restart"
    );
    for index in 16..32 {
        commit(&mut c, index);
    }
    ready(&mut c, 32);
    let grown = placement(&mut c);
    assert_eq!((grown.through, grown.ranges), (32, 8));
    assert_eq!(
        physical(root).rows(),
        [1; SLOTS],
        "a resumed history fills the free rows instead of restarting at row zero"
    );
    assert_eq!(grown.buckets[..4], partial.buckets[..4]);
    assert!(grown.buckets[4..].iter().all(|bytes| *bytes > 0));
    assert!(
        grown.buckets.iter().max().unwrap() - grown.buckets.iter().min().unwrap()
            <= physical(root).max
    );
    resumed.stop();
}

/// An explicit policy on a prefix that already wrote another one is refused
/// before any transfer.
#[test]
fn an_explicit_mode_is_refused_on_an_incompatible_prefix() {
    let dir = sample(24);
    let root = dir.path();
    let mut server = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 24);
    let sealed = placement(&mut c);
    assert_eq!(sealed.mode, CodePlacement::Cycle);
    let before = scan(root);
    server.stop();

    for mode in [CodePlacement::Digest, CodePlacement::Balanced] {
        let refused = open(root, Some(mode));
        assert!(
            refused.is_err(),
            "{mode:?} cannot be installed over a cycle prefix"
        );
    }
    assert_eq!(scan(root), before, "a refusal writes nothing");

    // The persisted policy still opens, and charging is unchanged.
    let store = open(root, None).unwrap();
    let offline = status(store.code_placement().unwrap());
    assert_eq!(
        (offline.mode, offline.marker, offline.through),
        (CodePlacement::Cycle, 108, 24)
    );
    drop(store);
    let mut resumed = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    let code = c.tier_code().unwrap();
    assert_eq!((code.created, code.written_bytes), (0, 0));
    assert_eq!(scan(root), before);
    resumed.stop();
}

/// A prefix sealed under the digest control can still be served, and the
/// control charges no marker.
#[test]
fn a_digest_prefix_needs_no_marker_after_a_restart() {
    let dir = sample(24);
    let root = dir.path();
    let mut server = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 24);
    let sealed = placement(&mut c);
    assert_eq!(
        (sealed.mode, sealed.durable, sealed.marker),
        (CodePlacement::Digest, false, 0)
    );
    let before = scan(root);
    server.stop();

    let store = open(root, None).unwrap();
    assert_eq!(
        status(store.code_placement().unwrap()).mode,
        CodePlacement::Digest
    );
    drop(store);
    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    ready(&mut c, 24);
    let after = placement(&mut c);
    assert_eq!((after.mode, after.marker), (CodePlacement::Digest, 0));
    assert_eq!(scan(root), before);
    assert_eq!(c.tier_code().unwrap().created, 0);
    resumed.stop();
}
