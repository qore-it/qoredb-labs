//! A partial drain, a process kill and rebind, then continued growth.
use super::support::*;
use crate::placement::support::{open, physical, placement, ready, scan, status};
use crate::support::*;
use qoredb::CodePlacement;

/// The masked rows are durable: a killed sealer leaves the pieces alone, the
/// reopened prefix keeps its patterns, and the next bind continues the same
/// series from the committed loads instead of restarting it.
#[test]
fn growth_continues_the_masked_patterns_after_a_partial_drain_and_rebind() {
    let dir = ramp(40);
    let root = dir.path();
    assert_eq!(seal_backlog(root, 40), 10, "ten sealed ranges with no tier");
    let sizes = lengths(root, 40);
    let rising = sizes.rising();
    assert_eq!(rising.len(), 10);

    // A throttled sealer drains part of the backlog; the process is then killed.
    let mut first = bind(root, Open::of(CodePlacement::Window).throttle(500)).unwrap();
    let mut c = first.client();
    let drained = wait_ranges(&mut c, 6);
    assert!(
        (6..10).contains(&drained),
        "the throttle stopped short of the full backlog"
    );
    let partial = placement(&mut c);
    assert_eq!(partial.ranges, drained);
    let loads = partial.mask.expect("a masked prefix reports its patterns");
    let kept = scan(root);
    first.stop();

    // Requiring another policy is refused before any transfer, and writes nothing.
    let refused = open(root, Some(CodePlacement::Online));
    assert!(refused.is_err(), "no switch from a window prefix to online");
    assert_eq!(scan(root), kept, "a refusal writes nothing");

    // Reopening without a mode inherits the committed policy and its rows.
    let offline = open(root, None).unwrap();
    let remembered = status(offline.code_placement().unwrap());
    assert_eq!(
        (remembered.mode, remembered.durable, remembered.marker),
        (CodePlacement::Window, true, 172)
    );
    assert_eq!(
        (remembered.through, remembered.ranges),
        (partial.through, drained)
    );
    assert_eq!(
        remembered.mask,
        Some(loads),
        "the marker kept the committed per-pattern loads"
    );
    drop(offline);

    // The inherited bind finishes the backlog at the shared service.
    let mut resumed = bind(root, Open::inherited()).unwrap();
    let mut c = resumed.client();
    let state = c.tier_code().unwrap();
    assert_eq!(state.created, 0, "rebinding rewrote no piece");
    ready(&mut c, 40);
    let mut remaining = 10 - drained;
    let finish = c.code_window().unwrap();
    assert_eq!(finish.mode, CodePlacement::Window);
    assert_eq!(
        (
            finish.decisions,
            finish.visible_ranges,
            finish.preview_ranges
        ),
        (remaining, remaining * (remaining + 1) / 2, remaining - 1),
        "only the new transfers are counted, with their remaining backlog"
    );
    assert_eq!(
        finish.preview_bytes,
        rising[(drained + 1) as usize..]
            .iter()
            .map(|(_, len)| len)
            .sum::<u64>(),
        "the rebind re-reads the real hints it lost, never the installed prefix"
    );
    assert_eq!((finish.max_backlog, finish.last_visible), (remaining, 1));

    // Growth continues the mask instead of restarting the series.
    for index in 40..44 {
        let receipt = c
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    ready(&mut c, 44);
    let grown = placement(&mut c);
    assert_eq!((grown.through, grown.ranges), (44, 11));
    let after = checked(&grown, root);
    for row in 0..16 {
        assert!(
            after[row] >= loads[row],
            "growth only adds half pieces to a committed pattern"
        );
    }
    let files = scan(root);
    for (name, rows) in &kept {
        assert_eq!(files.get(name), Some(rows), "a committed piece moved");
    }
    let fresh: Vec<_> = physical(root)
        .pieces
        .into_iter()
        .filter(|piece| !kept.contains_key(&piece.name))
        .collect();
    let w = c.code_window().unwrap();
    remaining += 1;
    assert_eq!(
        fresh.len() as u64,
        remaining,
        "only the ranges left in the backlog and the grown range appeared"
    );
    assert_eq!(w.decisions, remaining, "only new placement transfers");
    assert_eq!(w.last_visible, 1);
    let newest = fresh
        .iter()
        .max_by_key(|piece| piece_bytes(root, piece))
        .expect("the grown range is the longest");
    assert_eq!(
        w.last_mask,
        Some(pattern(newest)),
        "the last committed pattern is the one on disk"
    );
    resumed.stop();

    // The offline handle reports the same grown patterns.
    let offline = open(root, None).unwrap();
    let final_status = status(offline.code_placement().unwrap());
    assert_eq!(
        (final_status.mode, final_status.mask),
        (CodePlacement::Window, grown.mask)
    );
    assert_eq!((final_status.through, final_status.ranges), (44, 11));
}
