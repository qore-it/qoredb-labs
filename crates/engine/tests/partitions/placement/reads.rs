//! Verified sparse and whole reads, degraded rebinding, pins and duplicate ids.
use super::*;
use crate::support::*;
use qoredb::{CodePlacement, TierReadMode};

/// Sparse frame reads and whole range reads agree with the independent oracle
/// on a coded placement, and shared proofs leave both spans intact.
#[test]
fn verified_sparse_and_whole_reads_agree_on_a_coded_placement() {
    let mut verified = Vec::new();
    for (mode, reads, shared) in [
        (CodePlacement::Cycle, TierReadMode::Frame, true),
        (CodePlacement::Balanced, TierReadMode::Frame, false),
        (CodePlacement::Balanced, TierReadMode::Whole, false),
    ] {
        let dir = sample(32);
        let root = dir.path();
        let mut setup = Setup::of(mode, reads);
        if shared {
            setup = setup.shared();
        }
        let mut server = serve(root, setup).unwrap();
        let mut c = server.client();
        ready(&mut c, 32);
        if reads == TierReadMode::Frame {
            let proven = proofs(&mut c, 32, 32);
            assert!(!proven.pending);
            assert_eq!((proven.info.through, proven.info.ranges), (32, 8));
            assert!(proven.info.proof_bytes > 0);
        }
        let cut = c.pin("main", None).unwrap();
        let before = c.tier_code().unwrap();
        for index in 0..ENTITIES {
            let found = point(&mut c, &cut, &entity(index), Selector::Latest).unwrap();
            let (transaction, text) = latest(32, index).unwrap();
            assert_eq!(
                found.version.id,
                VersionId {
                    transaction,
                    ordinal: 0
                }
            );
            assert_eq!(found.version.operation.payload(), Some(text.as_str()));
        }
        let after = c.tier_code().unwrap();
        assert!(after.verified_reads > before.verified_reads);
        assert!(after.shard_reads >= before.shard_reads + 2);
        assert_eq!(
            (after.pair_rejections, after.missing),
            (before.pair_rejections, before.missing),
            "every coded pair verified"
        );
        if reads == TierReadMode::Frame {
            let state = c.tier_reads().unwrap();
            assert!(state.frame_reads > 0);
            assert_eq!(state.whole_reads, 0, "sparse reads do not fetch a range");
        }
        verified.push((mode, reads, answers(&mut c, &cut)));
        server.stop();
    }
    for (mode, reads, found) in &verified[1..] {
        assert_eq!(
            found, &verified[0].2,
            "{mode:?} {reads:?} changed a verified answer"
        );
    }
}

/// Two whole groups offline still answer from the surviving pair, and the
/// restored directories rebind without rewriting anything.
#[test]
fn two_group_outage_serves_degraded_reads_then_rebinds() {
    let dir = sample(32);
    let root = dir.path();
    let mut server = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Frame),
    )
    .unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let proven = proofs(&mut c, 32, 32);
    assert!(!proven.pending);
    let sealed = placement(&mut c);
    let cut = c.pin("main", None).unwrap();
    let expected = answers(&mut c, &cut);
    let written = physical(root);
    let files = scan(root);
    server.stop();

    let lost = 0b1100_1100;
    move_members(root, lost, true);
    // An active sealer needs all eight slots; a paused bind serves two losses.
    assert!(
        serve(
            root,
            Setup::of(CodePlacement::Balanced, TierReadMode::Frame)
        )
        .is_err()
    );
    let mut degraded = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Frame).paused(),
    )
    .unwrap();
    let mut c = degraded.client();
    let state = c.tier_code().unwrap();
    assert_eq!(state.available_mask, !lost);
    assert_eq!((state.head, state.external_through), (32, 32));
    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.durable, p.marker),
        (CodePlacement::Balanced, true, 108)
    );
    assert_eq!((p.through, p.ranges), (32, 8));
    let before = c.tier_code().unwrap();
    assert_eq!(answers(&mut c, &cut), expected, "degraded answers changed");
    let after = c.tier_code().unwrap();
    assert!(after.pair_checks > before.pair_checks);
    assert_eq!(
        after.pair_rejections, 0,
        "the surviving pair verified every reconstruction"
    );
    // Hot writes keep publishing while transfer and proof builds stay paused.
    assert_eq!(commit(&mut c, 32).sequence, 33);
    assert_eq!(c.tier_code().unwrap().head, 33);
    degraded.stop();

    move_members(root, lost, false);
    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    let state = c.tier_code().unwrap();
    assert_eq!((state.available_mask, state.created), (255, 0));
    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.buckets, p.slots),
        (CodePlacement::Balanced, sealed.buckets, sealed.slots)
    );
    assert_eq!(scan(root), files, "rebinding restored the same pieces");
    let restored = physical(root);
    assert_eq!(restored.bytes, written.bytes, "rebinding rewrote no piece");
    assert_eq!(restored.counts, written.counts);
    assert_eq!(answers(&mut c, &cut), expected);
    let head = c.pin("main", None).unwrap();
    assert_latest(&mut c, &head, 33);
    resumed.stop();
}

/// Old pins, a writable fork and duplicate request identities are unchanged by
/// the placement policy, and a retry adds no coded range.
#[test]
fn old_pins_forks_and_duplicate_identities_survive_a_coded_policy() {
    let dir = sample(24);
    let root = dir.path();
    let mut server = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Whole),
    )
    .unwrap();
    let mut c = server.client();
    ready(&mut c, 24);
    let old = c.pin("main", None).unwrap();
    let old_answers = answers(&mut c, &old);
    c.fork("draft", &old).unwrap();
    let inherited = c.pin("draft", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let limits = PageLimits {
        rows: 5,
        ..Default::default()
    };
    let delivery = c.poll("consumer", limits, 0).unwrap();
    let retried = c.commit(&request("w4", mutation(4))).unwrap();
    assert_eq!(retried.sequence, 5);
    let objects = scan(root).len();

    for index in 24..32 {
        commit(&mut c, index);
    }
    ready(&mut c, 32);
    assert_eq!(
        scan(root).len(),
        objects + 2,
        "growth sealed two new ranges"
    );
    assert_eq!(c.poll("consumer", limits, 0).unwrap(), delivery);
    assert_eq!(answers(&mut c, &old), old_answers, "an old pin moved");
    assert_latest(&mut c, &inherited, 24);
    let head = c.pin("main", None).unwrap();
    assert_latest(&mut c, &head, 32);

    // The same identity returns the recorded answer from the coded tier.
    assert_eq!(c.commit(&request("w4", mutation(4))).unwrap(), retried);
    assert_eq!(
        c.outcome("w4").unwrap().unwrap().status,
        TransactionStatus::Committed
    );
    assert_eq!(
        scan(root).len(),
        objects + 2,
        "a retry wrote no extra range"
    );
    let p = placement(&mut c);
    assert_eq!(p.ranges as usize, objects + 2);
    server.stop();
}
