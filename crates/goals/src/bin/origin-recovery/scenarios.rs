use super::model::*;
use serde::Serialize;

#[derive(Serialize)]
pub struct Boundary {
    missing: usize,
    solitary: u32,
    chosen: u32,
    unbound_gap: u32,
    linked_gap: u32,
    linked_observations: u64,
    refusals: Vec<&'static str>,
}

fn participants(peers: &mut [Promise], absent: usize, term: u32) -> Vec<Promise> {
    peers
        .iter_mut()
        .filter(|r| r.bit & absent == 0)
        .map(|r| r.fence(term).unwrap())
        .collect()
}

fn linked(e: &Epoch<'_>) -> (u32, u64) {
    let mut worst = 0;
    let mut checked = 0;
    let width = e.binding.width;
    for missing in 0..=e.witnesses() {
        if e.layout.bounds(0, missing).is_none() {
            continue;
        }
        for (s, &front) in e.layout.release.iter().enumerate() {
            let visible = s & !missing;
            let (lo, hi) = e.range(Evidence { visible, missing }).unwrap();
            // Without a newer mark the highest visible wave is authoritative.
            assert!(lo <= front && front <= hi && e.layout.release[missing] == 0);
            worst = worst.max(hi - lo);
            checked += 1;
            // A visible successor includes proof that the parent fully closed.
            if visible != 0 {
                let lower = width + lo;
                let upper = width + hi;
                assert!((lower..=upper).contains(&(width + front)));
                worst = worst.max(upper - lower);
                checked += 1;
            }
        }
    }
    (worst, checked)
}

pub fn exercise(e: &Epoch<'_>) -> Boundary {
    let f = e.layout;
    let all = e.witnesses();
    let lost = f.chain[0];
    let pair = all ^ lost;
    let orphan = lost.trailing_zeros() as usize;
    let other = Binding {
        manifest: e.binding.manifest + 1,
        ..e.binding
    };
    let mut peers: Vec<_> = (0..f.marks)
        .map(|i| Promise {
            bit: 1 << i,
            binding: e.binding,
            term: 1,
            mark: false,
            accepted: None,
        })
        .collect();
    let mut refusals = Vec::new();
    assert_eq!(peers[0].mark(1, other), Err(Refusal::Binding));
    refusals.push("other-manifest");
    for r in &mut peers {
        if pair & r.bit != 0 {
            r.mark(1, e.binding).unwrap();
        }
    }
    let first = participants(&mut peers, 0, 2);
    let a = e.recover(2, &first).unwrap();
    peers[orphan].accept(a.ballot).unwrap();
    assert_eq!(peers[orphan].mark(1, e.binding), Err(Refusal::Stale));
    refusals.push("delayed-mark");
    assert_eq!(
        e.activate(a, 1 << orphan, 1 << orphan, Some(e.binding)),
        Err(Refusal::Unknown)
    );
    refusals.push("lone-accept");
    let second = participants(&mut peers, lost, 3);
    let b = e.recover(3, &second).unwrap();
    assert_eq!(a.ballot.through, f.guaranteed);
    assert_eq!(b.ballot.through, f.healthy);
    assert!(a.ballot.through < b.ballot.through);
    for r in &mut peers {
        if pair & r.bit != 0 {
            r.accept(b.ballot).unwrap();
        }
    }
    assert_eq!(
        e.activate(b, pair, 0, Some(e.binding)),
        Err(Refusal::Unknown)
    );
    refusals.push("unapplied");
    assert_eq!(e.activate(b, pair, pair, None), Err(Refusal::MissingRoot));
    refusals.push("absent-root");
    let changed = Binding {
        parent: e.binding.parent + 1,
        ..e.binding
    };
    assert_eq!(
        e.activate(b, pair, pair, Some(changed)),
        Err(Refusal::MissingRoot)
    );
    refusals.push("foreign-parent");
    let exposed = e.activate(b, pair, pair, Some(e.binding)).unwrap();
    let mut third = participants(&mut peers, 0, 4);
    assert_eq!(peers[orphan].accept(b.ballot), Err(Refusal::Stale));
    refusals.push("old-recovery");
    let picked = e.recover(4, &third).unwrap();
    third.reverse();
    assert_eq!(e.recover(4, &third), Ok(picked));
    assert_eq!(picked.ballot.through, exposed);
    assert_eq!(picked.ballot.evidence, b.ballot.evidence);
    assert_eq!(e.recover(4, &second), Err(Refusal::Stale));
    refusals.push("reused-promises");
    assert_eq!(e.recover(4, &third[..1]), Err(Refusal::Coverage));
    refusals.push("missing-cover");
    assert_eq!(e.recover(4, &[third[0], third[0]]), Err(Refusal::Coverage));
    refusals.push("duplicate-witness");
    let wrong = Ballot {
        through: b.ballot.through - 1,
        ..b.ballot
    };
    assert_eq!(
        e.choose(4, b.ballot.evidence, Some(wrong)),
        Err(Refusal::Conflict)
    );
    refusals.push("different-cut");
    let other_wave = Ballot {
        binding: Binding {
            wave: 2,
            ..e.binding
        },
        ..b.ballot
    };
    assert_eq!(
        e.choose(4, b.ballot.evidence, Some(other_wave)),
        Err(Refusal::Binding)
    );
    refusals.push("different-epoch");
    let unbound_gap = 2 * f.healthy - f.guaranteed;
    let (linked_gap, linked_observations) = linked(e);
    assert!(unbound_gap > e.cap && linked_gap <= e.cap);
    Boundary {
        missing: lost,
        solitary: a.ballot.through,
        chosen: exposed,
        unbound_gap,
        linked_gap,
        linked_observations,
        refusals,
    }
}
