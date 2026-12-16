//! A sealed backlog: what a decision may see, and the one choice it freezes.
use super::support::*;
use crate::placement::support::{ROWS, answers, open, physical, placement, proofs, ready, status};
use crate::support::*;
use qoredb::{CodePlacement, TierReadMode};

#[test]
fn replay_carries_checked_assignments_across_pages_and_pins_only_the_original_prefix() {
    let dir = ramp(48);
    let root = dir.path();
    assert_eq!(seal_backlog(root, 48), 12);
    let mut server = bind(
        root,
        Open::of(CodePlacement::Window).reads(TierReadMode::Frame),
    )
    .unwrap();
    let mut c = server.client();
    let mut other = server.client();
    ready(&mut c, 48);
    assert!(c.code_replay(0, 0).is_err());
    assert!(c.code_replay(0, 257).is_err());
    let first = c.code_replay(0, 5).unwrap();
    assert_eq!(first.next, Some(20));
    assert_eq!((first.checked_ranges, first.pending_ranges), (0, 5));
    assert_eq!(first.record_bytes, 5 * (116 + 36 * 4));
    assert_eq!(first.lookahead_ranges, 0);
    assert!(other.code_replay(20, 2).is_err());
    assert!(c.code_replay(21, 2).is_err());
    for i in 48..52 {
        other
            .commit(&request(&format!("w{i}"), ramp_put(i)))
            .unwrap();
    }
    ready(&mut other, 52);
    let before = c.tier_code().unwrap();
    let second = c.code_replay(20, 4).unwrap();
    assert_eq!(
        (second.checked_ranges, second.pending_ranges, second.next),
        (1, 8, Some(36))
    );
    let last = c.code_replay(36, 256).unwrap();
    assert_eq!(
        (last.external_ranges, last.through, last.checked_ranges),
        (12, 48, 12)
    );
    assert_eq!(
        (last.lookahead_bytes, last.pending_ranges, last.next),
        (0, 0, None)
    );
    assert!(c.code_replay(36, 1).is_err());
    let fresh = c.code_replay(0, 256).unwrap();
    assert_eq!(
        (fresh.external_ranges, fresh.through, fresh.checked_ranges),
        (13, 52, 13)
    );
    assert_eq!(c.tier_code().unwrap(), before);
    server.stop();
}

#[test]
fn a_full_backlog_plans_every_sealed_range_and_freezes_one_choice() {
    let dir = ramp(20);
    let root = dir.path();
    assert_eq!(seal_backlog(root, 20), 5, "five sealed ranges with no tier");
    let snapshot = copy(root);
    let sizes = lengths(snapshot.path(), 20);
    assert_eq!(sizes.len(), 5);
    let rising = sizes.rising();

    // Before the first transfer the requested policy reports empty rows and no
    // marker: nothing is durable until a range is actually placed.
    let fresh = status(
        open(root, Some(CodePlacement::Window))
            .unwrap()
            .code_placement()
            .unwrap(),
    );
    assert_eq!(
        (fresh.mode, fresh.durable, fresh.marker, fresh.mask),
        (CodePlacement::Window, false, 0, Some([0; 16]))
    );
    assert_eq!(fresh.ranges, 0);

    let mut server = bind(root, Open::of(CodePlacement::Window)).unwrap();
    let mut c = server.client();
    ready(&mut c, 20);
    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.through, p.ranges),
        (CodePlacement::Window, 20, 5)
    );
    assert_eq!(
        (p.durable, p.marker),
        (true, 172),
        "a masked prefix carries one 172-byte marker"
    );
    let loads = checked(&p, root);
    assert_eq!(p.odd, sizes.odd(), "odd_ranges counts odd objects");
    sizes.check(root);
    assert_eq!(
        2 * loads.iter().sum::<u64>(),
        p.bytes + p.odd,
        "every original range byte lands in exactly two half pieces"
    );

    // One decision per range: 5+4+3+2+1 visible, four later ranges previewed
    // once each, and the final decision sees only the range it installs.
    let w = c.code_window().unwrap();
    assert_eq!((w.mode, w.limit), (CodePlacement::Window, 9));
    assert_eq!(
        (w.store_id, w.head, w.external_through, w.external_ranges),
        (p.store, 20, 20, 5)
    );
    assert_eq!(
        (w.decisions, w.visible_ranges, w.preview_ranges),
        (5, 15, 4)
    );
    assert_eq!(
        w.preview_bytes,
        rising[1..].iter().map(|(_, len)| len).sum::<u64>(),
        "preview_bytes is the real original length of every later sealed range"
    );
    assert_eq!((w.max_visible, w.max_backlog, w.last_visible), (5, 5, 1));
    assert!(
        w.edits <= w.decisions * 32,
        "the bounded search cannot edit beyond its step budget"
    );
    assert!(
        w.max_planning_us <= w.planning_us,
        "one decision cannot exceed the planning total"
    );
    let last = physical(root)
        .pieces
        .into_iter()
        .find(|piece| piece.name == rising[4].0)
        .expect("the last installed range");
    assert_eq!(
        w.last_mask,
        Some(pattern(&last)),
        "the final decision's committed pattern"
    );

    let cut = c.pin("main", None).unwrap();
    let expected = answers(&mut c, &cut);
    server.stop();

    // The online control on the same closed seed never sees more than one range.
    let control = copy(snapshot.path());
    let online = bind(control.path(), Open::of(CodePlacement::Online)).unwrap();
    let mut o = online.client();
    ready(&mut o, 20);
    let op = placement(&mut o);
    assert_eq!(
        (op.mode, op.through, op.ranges),
        (CodePlacement::Online, 20, 5)
    );
    checked(&op, control.path());
    assert_eq!(
        answers(&mut o, &cut),
        expected,
        "placement changed an answer"
    );
    let ow = o.code_window().unwrap();
    assert_eq!((ow.mode, ow.limit), (CodePlacement::Online, 1));
    assert_eq!(
        (ow.decisions, ow.visible_ranges, ow.max_visible),
        (5, 5, 1),
        "the online limit admits the current range only"
    );
    assert_eq!(
        (ow.preview_ranges, ow.preview_bytes, ow.edits),
        (0, 0, 0),
        "the online control holds no preview and no search"
    );
    assert_eq!(ow.max_backlog, 5, "the sealed backlog is still counted");
}

/// A window that is only ever handed one range reproduces the online control:
/// the same masks, the same per-slot files and the same answers. Ranges are
/// sealed one at a time, so no backlog is visible to either policy.
#[test]
fn a_one_range_horizon_reproduces_the_online_control() {
    let dir = temp();
    Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    let window = copy(dir.path());
    let online = copy(dir.path());

    let mut served = bind(window.path(), Open::of(CodePlacement::Window)).unwrap();
    let mut w = served.client();
    let mut control = bind(online.path(), Open::of(CodePlacement::Online)).unwrap();
    let mut o = control.client();
    for batch in 0..4u64 {
        for index in (batch as usize * ROWS)..(batch as usize * ROWS + ROWS) {
            commit(&mut w, index);
            commit(&mut o, index);
        }
        ready(&mut w, (batch + 1) * ROWS as u64);
        ready(&mut o, (batch + 1) * ROWS as u64);
    }

    let wp = placement(&mut w);
    let op = placement(&mut o);
    assert_eq!(
        (wp.mode, wp.through, wp.ranges),
        (CodePlacement::Window, 16, 4)
    );
    assert_eq!(
        (op.mode, op.through, op.ranges),
        (CodePlacement::Online, 16, 4)
    );
    let loads = checked(&wp, window.path());
    assert_eq!(
        (wp.mask, wp.slots, wp.buckets, wp.peak),
        (op.mask, op.slots, op.buckets, op.peak),
        "a one-range view must place the same pieces in the same slots"
    );
    assert_eq!(
        loads,
        checked(&op, online.path()),
        "both policies charge the same per-pattern halves"
    );

    let ww = w.code_window().unwrap();
    assert_eq!((ww.mode, ww.limit), (CodePlacement::Window, 9));
    assert_eq!(
        (
            ww.decisions,
            ww.visible_ranges,
            ww.max_visible,
            ww.max_backlog
        ),
        (4, 4, 1, 1),
        "every decision saw exactly the range it installed"
    );
    assert_eq!(
        (
            ww.preview_ranges,
            ww.preview_bytes,
            ww.last_visible,
            ww.edits
        ),
        (0, 0, 1, 0)
    );
    let ow = o.code_window().unwrap();
    assert_eq!((ow.mode, ow.limit), (CodePlacement::Online, 1));
    assert_eq!(
        (
            ow.decisions,
            ow.visible_ranges,
            ow.max_visible,
            ow.max_backlog
        ),
        (4, 4, 1, 1)
    );
    assert_eq!(
        (
            ow.preview_ranges,
            ow.preview_bytes,
            ow.last_visible,
            ow.edits
        ),
        (0, 0, 1, 0)
    );

    let cut = w.pin("main", None).unwrap();
    let expected = answers(&mut w, &cut);
    assert_eq!(answers(&mut o, &cut), expected, "the two policies disagree");
    assert_eq!(
        ww.last_mask, ow.last_mask,
        "identical new placement transfers freeze the same choice"
    );

    // The same service serves frame reads with shared proofs.
    served.stop();
    control.stop();
    let mut proven = bind(
        window.path(),
        Open::of(CodePlacement::Window)
            .reads(TierReadMode::Frame)
            .shared(),
    )
    .unwrap();
    let mut f = proven.client();
    let state = proofs(&mut f, 16, 16);
    assert!(!state.pending);
    assert_eq!((state.info.through, state.info.ranges), (16, 4));
    assert!(state.info.proof_bytes > 0);
    let before = f.tier_code().unwrap();
    for index in 0..ENTITIES {
        let found = point(&mut f, &cut, &entity(index), Selector::Latest).unwrap();
        let (_, text) = latest(16, index).unwrap();
        assert_eq!(found.version.operation.payload(), Some(text.as_str()));
    }
    let after = f.tier_code().unwrap();
    assert!(after.verified_reads > before.verified_reads);
    assert_eq!((after.pair_rejections, after.missing), (0, 0));
    assert_eq!(answers(&mut f, &cut), expected);

    // Automatic reads learn a transient proof on the same masked placement.
    proven.stop();
    let mut auto = bind(
        window.path(),
        Open::of(CodePlacement::Window).reads(TierReadMode::Auto),
    )
    .unwrap();
    let mut a = auto.client();
    let before = a.tier_code().unwrap();
    let _ = point(&mut a, &cut, &entity(3), Selector::Latest).unwrap();
    let _ = point(&mut a, &cut, &entity(3), Selector::Latest).unwrap();
    let after = a.tier_code().unwrap();
    assert!(after.verified_reads > before.verified_reads);
    assert_eq!((after.pair_rejections, after.missing), (0, 0));
    assert_eq!(answers(&mut a, &cut), expected);
    auto.stop();
}
