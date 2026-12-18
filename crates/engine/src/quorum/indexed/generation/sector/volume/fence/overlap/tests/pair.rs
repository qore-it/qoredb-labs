use super::*;
use std::time::Duration;

const FIRST: [(usize, usize); 2] = [(0, 1), (1, 2)];

fn two(s: &Exchange, g: &Grant, targets: [(usize, usize); 2], shared: bool) -> Grant {
    let pair = s.reserve(g, targets).unwrap();
    thread::scope(|scope| {
        let a = scope.spawn(|| pair.prepare(0, |_| true));
        let b = pair.prepare(1, |_| true).unwrap();
        let a = a.join().unwrap().unwrap();
        assert_ne!(a.staged, b.staged);
    });
    assert!(pair.prepare(0, |_| true).is_err());
    assert!(s.reserve(g, targets).is_err());
    assert!(s.collect(g).is_err());
    let mut current = g.clone();
    for mask in if shared { &[3][..] } else { &[1, 2][..] } {
        let (n, _) = pair
            .select(
                *mask,
                |_| true,
                |next| {
                    assert!(s.lease(&current).is_err());
                    witness(s, next).unwrap();
                },
            )
            .unwrap();
        assert!(pair.select(*mask, |_| true, |_| {}).is_err());
        current = n;
    }
    current
}

#[test]
fn only_a_complete_cut_reopens_and_separate_cuts_preserve_disjoint_proofs() {
    for shared in [true, false] {
        let (root, digest, mut selected) = fixture();
        let pin = pin(&digest);
        let (s, mut g) = pin
            .open_bounded(root.path(), &selected, true, false, 2)
            .unwrap();
        let old = g.clone();
        for targets in [FIRST, [(0, 0), (1, 3)], [(0, 4), (1, 0)], [(0, 2), (1, 0)]] {
            let middle = selected.advance(&targets[..1]).unwrap();
            g = two(&s, &g, targets, shared);
            selected = if shared {
                selected.advance(&targets).unwrap()
            } else {
                middle.advance(&targets[1..]).unwrap()
            };
            assert!(
                pin.open_bounded(root.path(), &middle, true, false, 2)
                    .is_err()
            );
            assert_eq!(s.collect(&g).unwrap(), 0);
            witness(&s, &g).unwrap();
            assert!(s.lease(&old).is_err());
        }
        drop(s);
        let (s, n) = pin
            .open_bounded(root.path(), &selected, true, false, 2)
            .unwrap();
        witness(&s, &n).unwrap();
        assert!(s.lease(&g).is_err());
        assert_eq!(selected.turn(), if shared { 4 } else { 8 });
    }
}

#[test]
fn a_ready_repair_can_publish_while_the_peer_is_still_staged() {
    let (root, digest, base) = fixture();
    let (s, g) = pin(&digest)
        .open_bounded(root.path(), &base, true, false, 2)
        .unwrap();
    let pair = s.reserve(&g, FIRST).unwrap();
    let (send, wait) = mpsc::channel();
    let (go, resume) = mpsc::channel();
    pair.prepare(0, |_| true).unwrap();
    thread::scope(|scope| {
        let p = &pair;
        let b = scope.spawn(move || {
            p.prepare(1, |e| {
                if e == Edge::Staged {
                    send.send(()).unwrap();
                    resume.recv_timeout(Duration::from_secs(20)).unwrap();
                }
                true
            })
        });
        wait.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(matches!(
            pair.select(3, |_| true, |_| {}),
            Err(Failure::Unavailable)
        ));
        let (intermediate, _) = pair.select(1, |_| true, |_| {}).unwrap();
        assert!(!b.is_finished());
        witness(&s, &intermediate).unwrap();
        go.send(()).unwrap();
        b.join().unwrap().unwrap();
        let (fresh, _) = pair.select(2, |_| true, |_| {}).unwrap();
        assert!(s.lease(&intermediate).is_err());
        witness(&s, &fresh).unwrap();
    });
}

#[test]
fn even_a_rejoined_donor_with_no_retirement_requires_new_proof() {
    let (root, digest, base) = fixture();
    let (s, g) = pin(&digest)
        .open_bounded(root.path(), &base, true, false, 2)
        .unwrap();
    assert!(s.reserve(&g, [(0, 1), (0, 1)]).is_err());
    let pair = s.reserve(&g, [(0, 1), (0, 0)]).unwrap();
    for i in [0, 1] {
        pair.prepare(i, |_| true).unwrap();
    }
    assert!(matches!(
        pair.select(3, |_| true, |_| {}),
        Err(Failure::Invalid)
    ));
    let (n, retired) = pair.select(1, |_| true, |_| {}).unwrap();
    assert_eq!(retired, 0);
    assert!(matches!(
        pair.select(2, |_| true, |_| {}),
        Err(Failure::Stale)
    ));
    drop(pair);
    assert!(s.reserve(&n, [(0, 0), (1, 2)]).is_err());
    assert_eq!(s.collect(&n).unwrap(), 3);
    witness(&s, &n).unwrap();
}

#[test]
fn interrupted_two_slot_publication_reopens_only_the_named_selection() {
    for at in [Edge::Draining, Edge::Published, Edge::Serving] {
        let (root, digest, base) = fixture();
        let pin = pin(&digest);
        let (s, g) = pin
            .open_bounded(root.path(), &base, true, false, 2)
            .unwrap();
        let g = two(&s, &g, FIRST, true);
        let old = base.advance(&FIRST).unwrap();
        let targets = [(0, 1), (1, 2)];
        let new = old.advance(&targets).unwrap();
        let pair = s.reserve(&g, targets).unwrap();
        for i in [0, 1] {
            pair.prepare(i, |_| true).unwrap();
        }
        assert!(pair.select(3, |e| e != at, |_| {}).is_err());
        drop(pair);
        drop(s);
        let (current, wrong) = if at == Edge::Draining {
            (&old, &new)
        } else {
            (&new, &old)
        };
        assert!(
            pin.open_bounded(root.path(), wrong, true, false, 2)
                .is_err()
        );
        assert!(
            pin.open_exchange(root.path(), current, true, false)
                .is_err()
        );
        let (s, n) = pin
            .open_bounded(root.path(), current, true, false, 2)
            .unwrap();
        assert!(s.reserve(&n, targets).is_err());
        assert_eq!(s.collect(&n).unwrap(), 6);
        assert_eq!(s.collect(&n).unwrap(), 0);
        assert!(s.lease(&g).is_err());
        witness(&s, &n).unwrap();
    }
}

#[test]
fn a_lost_candidate_does_not_poison_the_other_and_rotation_revokes_both() {
    for revoke in [false, true] {
        let (root, digest, base) = fixture();
        let (s, g) = pin(&digest)
            .open_bounded(root.path(), &base, true, false, 2)
            .unwrap();
        let pair = s.reserve(&g, FIRST).unwrap();
        for i in [0, 1] {
            pair.prepare(i, |_| true).unwrap();
        }
        let next = if revoke {
            s.rotate(&g).unwrap()
        } else {
            touch(&root.path().join("slots/1-2-1/2.keys"));
            g
        };
        assert!(pair.select(3, |_| true, |_| {}).is_err());
        witness(&s, &next).unwrap();
        let selected = pair.select(1, |_| true, |_| {});
        assert_eq!(selected.is_err(), revoke);
        drop(pair);
        let fresh = selected.map_or(next, |v| v.0);
        assert_eq!(s.collect(&fresh).unwrap(), if revoke { 6 } else { 3 });
        witness(&s, &fresh).unwrap();
    }
}
