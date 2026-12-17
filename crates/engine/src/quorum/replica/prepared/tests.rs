use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};

pub(in crate::quorum::replica) struct Set {
    pub(in crate::quorum::replica) nodes: [Mutex<Replica>; 3],
    drop_mask: AtomicU8,
    absent: u8,
    alter: bool,
}
impl Network for &Set {
    fn send(&self, i: u8, p: &Packet) -> Option<Response> {
        if self.absent & (1 << i) != 0 {
            return None;
        }
        if p.is_learning() && self.drop_mask.load(Ordering::Acquire) & (1 << i) != 0 {
            return None;
        }
        let mut r = self.nodes[i as usize].lock().unwrap().handle(p.clone());
        if self.alter
            && i == 2
            && let Ok(Value::Ready(key, _)) = &mut r.value
        {
            key.push('f');
        }
        Some(r)
    }
}
pub(in crate::quorum::replica) fn open(path: &Path, cfg: Config) -> Set {
    let nodes = std::array::from_fn(|i| {
        let mut r = Replica::open(&path.join(i.to_string()), cfg, i as u8).unwrap();
        r.use_publication(Publication::Suffix).unwrap();
        Mutex::new(r)
    });
    Set {
        nodes,
        drop_mask: AtomicU8::new(0),
        absent: 0,
        alter: false,
    }
}
pub(in crate::quorum::replica) fn case() -> (tempfile::TempDir, Config, Set) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("db");
    let cfg = live::bootstrap(&path, [1, 2, 3]).unwrap();
    let peers = open(&path, cfg);
    (tmp, cfg, peers)
}

pub(in crate::quorum::replica) fn transactions(l: &Leader<&Set>, count: u64) -> Vec<Transaction> {
    (1..=count)
        .map(|id| {
            let mut t = l.begin(0, 0, id).unwrap();
            if id == 5 {
                assert!(
                    l.range(&mut t, 3, 5, Select::Latest)
                        .unwrap()
                        .items
                        .is_empty()
                );
            }
            if id != 7 {
                t.put(id as u8, 7, "red apple").unwrap();
            }
            t
        })
        .collect()
}

#[test]
fn width_is_measured_in_actual_decisions_not_manifests() {
    for mode in [Preparation::Log, Preparation::Span] {
        let (tmp, cfg, peers) = case();
        let mut l = Leader::elect(cfg, 1, &peers).unwrap();
        let inputs = transactions(&l, 9);
        assert!(matches!(
            l.prepare_ordered(mode, &inputs),
            Err(Failure::Limit)
        ));
        assert_eq!(l.certify_window(&inputs), Err(Failure::Limit));
        assert_eq!(l.certify(Mode::Ordered, &inputs[..8]), Err(Failure::Limit));
        let candidate = l.prepare_ordered(mode, &inputs[..8]).unwrap();
        assert!(l.read(0, Read::At(0, 1)).is_err());
        for node in &peers.nodes {
            let mut r = node.lock().unwrap();
            assert!(r.state.accepted.is_none());
            assert_eq!(r.projection().unwrap().debt, 0);
            assert!(r.record(1).is_err());
            assert_eq!(r.view.applied().0.through, 0);
            assert!(matches!(
                r.select_draft("mixed".into()),
                Err(Failure::Stale)
            ));
        }
        let actual = l.decide_prepared(candidate).unwrap();
        assert_eq!(actual.outcomes[4].verdict, Verdict::Conflict);
        assert_eq!(actual.outcomes[6].verdict, Verdict::ReadOnly);
        assert!(matches!(
            l.prepare_ordered(mode, &inputs[8..]),
            Err(Failure::Limit)
        ));
        for n in 0..=8 {
            assert!(l.read(0, Read::At(0, n)).is_ok());
        }
        drop(peers);
        let again = open(&tmp.path().join("db"), cfg);
        for n in &again.nodes {
            let r = n.lock().unwrap();
            let restored = if mode == Preparation::Span { 8 } else { 0 };
            assert_eq!(
                (r.restored_span(), r.work.replayed),
                (restored, 8 - restored)
            );
        }
        let mut l = Leader::elect(cfg, 2, &again).unwrap();
        for (chunk, outcomes) in inputs[..8].chunks(4).zip(actual.outcomes.chunks(4)) {
            let retry = l.certify(Mode::Ordered, chunk).unwrap();
            assert_eq!(retry.outcomes, outcomes);
            assert_eq!(retry.reused, [true; 4]);
        }
    }
}

#[test]
fn wrong_parent_term_and_disagreeing_deposits_are_not_votes() {
    let (_tmp, cfg, mut peers) = case();
    let first = Leader::elect(cfg, 1, &peers).unwrap();
    let tx = transactions(&first, 8);
    let abandoned = first.prepare_ordered(Preparation::Span, &tx).unwrap();
    let mut next = Leader::elect(cfg, 2, &peers).unwrap();
    assert_eq!(next.decide_prepared(abandoned), Err(Failure::Stale));
    let superseded = next.prepare_ordered(Preparation::Log, &tx).unwrap();
    next.certify(Mode::Ordered, &tx[..1]).unwrap();
    assert_eq!(next.decide_prepared(superseded), Err(Failure::Stale));
    assert!(first.read(0, Read::At(0, 0)).is_err());
    peers.alter = true;
    let current = Leader::elect(cfg, 3, &peers).unwrap();
    assert!(matches!(
        current.prepare_ordered(Preparation::Span, &tx[1..]),
        Err(Failure::Corrupt)
    ));
    for node in &peers.nodes {
        let n = node.lock().unwrap();
        assert!(n.state.accepted.is_none());
        assert_eq!(n.state.head.slot, 1);
    }
}

#[test]
fn partial_learning_and_only_acceptance_recover_the_same_order() {
    for mask in [0b110, 0b111] {
        let (tmp, cfg, peers) = case();
        let mut l = Leader::elect(cfg, 1, &peers).unwrap();
        let tx = transactions(&l, 8);
        let candidate = l.prepare_ordered(Preparation::Span, &tx).unwrap();
        peers.drop_mask.store(mask, Ordering::Release);
        assert_eq!(l.decide_prepared(candidate), Err(Failure::Unknown));
        assert_eq!(l.read(0, Read::At(0, 0)), Err(Failure::Unknown));
        drop(peers);
        let again = open(&tmp.path().join("db"), cfg);
        let mut l = Leader::elect(cfg, 2, &again).unwrap();
        assert_eq!(l.head().slot, 8);
        assert_eq!(
            l.certify(Mode::Ordered, &tx[4..]).unwrap().outcomes[0].verdict,
            Verdict::Conflict
        );
    }
}

#[test]
fn no_implicit_fallback_from_a_forged_or_missing_index() {
    let (tmp, cfg, peers) = case();
    let mut l = Leader::elect(cfg, 1, &peers).unwrap();
    let tx = transactions(&l, 8);
    let candidate = l.prepare_ordered(Preparation::Span, &tx).unwrap();
    l.decide_prepared(candidate).unwrap();
    let mut replica = peers.nodes[1].lock().unwrap();
    let mut cert = replica.certificate(8).unwrap();
    cert.image = Some("0".repeat(64));
    let state = replica.state.clone();
    replica
        .persist(state, vec![row("slot/8".into(), &cert).unwrap()])
        .unwrap();
    drop(replica);
    drop(peers);
    assert!(Replica::open(&tmp.path().join("db/1"), cfg, 1).is_err());
}

#[test]
fn one_visible_acceptance_covers_both_outcomes_of_a_missing_vote() {
    for hidden in [false, true] {
        let (tmp, cfg, peers) = case();
        let l = Leader::elect(cfg, 1, &peers).unwrap();
        let tx = transactions(&l, 8);
        let p = l.prepare_ordered(Preparation::Span, &tx).unwrap();
        for (i, node) in peers.nodes.iter().enumerate() {
            if i == 0 || i == 2 && hidden {
                let mut voter = node.lock().unwrap();
                voter.select_draft(p.identity().to_owned()).unwrap();
            }
        }
        drop(peers);
        let mut again = open(&tmp.path().join("db"), cfg);
        again.absent = 1 << 2;
        for (i, node) in again.nodes[..2].iter().enumerate() {
            let r = node.lock().unwrap();
            assert_eq!(r.state.head.slot, 0);
            assert_eq!(
                r.state.accepted.as_ref().map_or(0, Accepted::width),
                if i == 0 { 8 } else { 0 }
            );
        }
        let mut next = Leader::elect(cfg, 2, &again).unwrap();
        assert_eq!(next.head().slot, 8);
        assert_eq!(
            next.certify(Mode::Ordered, &tx[4..]).unwrap().reused,
            [true; 4]
        );
    }
}

#[test]
fn erasure_after_staging_fences_activation_and_retained_old_views() {
    use branches::{Edit, Rule};
    let (_tmp, cfg, peers) = case();
    let mut l = Leader::elect(cfg, 1, &peers).unwrap();
    let tx = transactions(&l, 8);
    let p = l.prepare_ordered(Preparation::Span, &tx).unwrap();
    let base = tx[0].view().clone();
    let erase = Command {
        actor: 0,
        request: Request {
            id: 99,
            base: base.clone(),
            action: Action::Policy(Rule::Erase(1)),
        },
    };
    l.commit(&erase).unwrap();
    assert_eq!(l.decide_prepared(p), Err(Failure::Stale));
    assert_eq!(l.head().slot, 1);
    assert!(l.read(0, Read::Point(base, 1, Select::Latest)).is_err());
    for r in &peers.nodes {
        r.lock().unwrap().flush_projection().unwrap();
    }
    let mut changed = l.begin(0, 0, 100).unwrap();
    changed.put(1, 1, "never publish").unwrap();
    assert!(matches!(
        l.prepare_ordered(Preparation::Span, &[changed]),
        Err(Failure::Rejected(branches::Error::Erased))
    ));
    let Answer::View(now) = l.read(0, Read::At(0, 1)).unwrap() else {
        panic!("missing view")
    };
    let Answer::Point(read) = l.read(0, Read::Point(now, 1, Select::Latest)).unwrap() else {
        panic!("missing point")
    };
    assert!(read.document.is_none_or(|d| d.edit == Edit::Erased));
}
