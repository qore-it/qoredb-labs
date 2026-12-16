//! Writes, pins, a writable fork and duplicate identities under a window.
use super::support::*;
use crate::placement::support::{answers, placement, ready, scan};
use crate::support::*;
use qoredb::CodePlacement;

/// A window that drains a backlog while the same writer keeps publishing, with
/// an old pin, a fork, a subscription and a duplicate identity in flight. None
/// of those adds a coded range, moves a piece, or resolves differently.
#[test]
fn writes_pins_a_fork_and_a_retry_leave_a_window_placement_alone() {
    let dir = ramp(28);
    let root = dir.path();
    assert_eq!(
        seal_backlog(root, 28),
        7,
        "seven sealed ranges with no tier"
    );
    let mut server = bind(root, Open::of(CodePlacement::Window).throttle(50)).unwrap();
    let mut c = server.client();
    let mut second = server.client();

    // The first decision sees the whole sealed backlog before it installs.
    wait_ranges(&mut c, 1);
    let first = c.code_window().unwrap();
    assert_eq!(
        (first.max_backlog, first.limit),
        (7, 9),
        "the first decision still sees every pre-sealed range"
    );
    assert!(first.decisions >= 1 && first.visible_ranges >= 7);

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

    // The writer keeps publishing while the window drains and seals new ranges.
    for index in 28..36 {
        let receipt = second
            .commit(&request(&format!("w{index}"), mutation(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    let retried = c.commit(&request("w4", ramp_put(4))).unwrap();
    assert_eq!(retried.sequence, 5);
    ready(&mut c, 36);

    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.through, p.ranges),
        (CodePlacement::Window, 36, 9)
    );
    checked(&p, root);
    let objects = scan(root).len();
    assert_eq!(objects, 9, "nine sealed ranges, one coded object each");

    // A duplicate request identity returns the recorded answer and writes nothing.
    assert_eq!(c.commit(&request("w4", ramp_put(4))).unwrap(), retried);
    assert_eq!(
        c.outcome("w4").unwrap().unwrap().status,
        TransactionStatus::Committed
    );
    assert_eq!(scan(root).len(), objects, "a retry wrote no extra range");

    // The placement policy changes none of the pinned answers or the feed.
    assert_eq!(answers(&mut c, &old), old_answers, "an old pin moved");
    assert_eq!(
        answers(&mut c, &inherited),
        old_answers,
        "a fork changed its parent history"
    );
    let head = c.pin("main", None).unwrap();
    assert!(
        answers(&mut c, &head).events > old_answers.events,
        "the newer cut still sees the grown history"
    );
    assert_eq!(c.poll("consumer", limits, 0).unwrap(), delivery);
    assert_eq!(c.pin("main", None).unwrap(), head);

    let w = c.code_window().unwrap();
    assert_eq!(w.decisions, 9, "one decision per new placement transfer");
    assert_eq!(w.last_visible, 1);
    assert!(w.visible_ranges >= w.decisions);
    assert!(w.edits <= w.decisions * 32);
    assert!(w.max_planning_us <= w.planning_us);
    server.stop();
}
