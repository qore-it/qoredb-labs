use super::support::*;
use super::*;
use crate::quorum::QuorumLayout;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

type Entry = (Packet, Vec<u8>);
type Log = Arc<Mutex<[Vec<Entry>; 3]>>;

#[derive(Clone)]
pub(super) struct TraceNet {
    net: TestNet,
    active: Arc<AtomicBool>,
    entries: Log,
}

pub(super) struct TraceControl {
    active: Arc<AtomicBool>,
    entries: Log,
}

impl TraceNet {
    pub(super) fn new(net: TestNet) -> (Self, TraceControl) {
        let active = Arc::new(AtomicBool::new(false));
        let entries: Log = Arc::new(Mutex::new(std::array::from_fn(|_| Vec::new())));
        (
            Self {
                net,
                active: active.clone(),
                entries: entries.clone(),
            },
            TraceControl { active, entries },
        )
    }
}

impl Network for TraceNet {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let response = self.net.send(id, p)?;
        if self.active.load(Ordering::SeqCst) {
            let packet = p.clone().logical_offer().unwrap();
            let raw = serde_json::to_vec(&response).expect("encode response");
            self.entries.lock().unwrap()[usize::from(id)].push((packet, raw));
        }
        Some(response)
    }
}

impl TraceControl {
    pub(super) fn start(&self) {
        self.active.store(true, Ordering::SeqCst);
    }

    pub(super) fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
    }

    pub(super) fn image(&self, config: Config, term: u64, member: u8) -> indexed::Image {
        let trace: Vec<(Packet, Response)> = {
            let entries = self.entries.lock().unwrap();
            entries[usize::from(member)]
                .iter()
                .map(|(packet, raw)| {
                    let response = serde_json::from_slice(raw).expect("decode response");
                    (packet.clone(), response)
                })
                .collect()
        };
        indexed::capture(config, term, member, &trace).expect("capture independent image")
    }
}

fn ids(start: u64) -> [u64; 8] {
    std::array::from_fn(|i| start + i as u64)
}

fn pending(net: &TestNet, bit: u8) -> Head {
    let r = net.peers[bit.trailing_zeros() as usize].lock().unwrap();
    let s = r.snapshot().unwrap();
    assert_eq!(s.head.slot, 8);
    let proposal = s.pending.expect("unlearned durable ballot");
    assert_eq!(proposal.slot, 16);
    proposal
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NewVotes {
    Bridge,
    Joiner,
    Both,
}

fn stored(r: &Replica, head: &Head, t: &Transaction, slices: bool) {
    let payload = r.vote_value(head).unwrap();
    assert_eq!(payload.starts_with("Q69:"), slices);
    if slices {
        let raw = serde_json::to_string(&serde_json::to_value(&t.input).unwrap()).unwrap();
        assert_eq!(payload, format!("Q69:C:{}:{raw}", digest(&raw)));
    }
}

pub(super) fn losing_bridge_case(old: u8, new: u8, layout: QuorumLayout, votes: NewVotes) {
    let d = Domain::new();
    let leaver = old & !new;
    let joiner = new & !old;
    let bridge = old & new;
    let first = d.reopen(old, 7, 7);
    let mut leader = Leader::elect_layout(d.cfg, 1, first.clone(), layout).unwrap();
    let prefix = window(&leader, ids(100), 10, 0);
    let prefix_batch = publish_checked(&mut leader, &prefix, 1);
    flush(&first);
    for bit in [leaver, bridge] {
        let node = first.peers[bit.trailing_zeros() as usize].lock().unwrap();
        for (i, t) in prefix.iter().enumerate() {
            stored(
                &node,
                &node.head_at(i as u64 + 1).unwrap(),
                t,
                layout.slices,
            );
        }
    }
    drop(leader);
    drop(first);

    let prior = d.reopen(old, leaver, 0);
    let mut leader = Leader::elect_layout(d.cfg, 2, prior.clone(), layout).unwrap();
    let abandoned = window(&leader, ids(200), 30, 1);
    let offer = leader.prepare_cut(CutMode::InlineSeal, &abandoned).unwrap();
    assert_eq!(leader.publish_cut(offer), Err(Failure::Unknown));
    let stale = pending(&prior, leaver);
    stored(
        &prior.peers[leaver.trailing_zeros() as usize]
            .lock()
            .unwrap(),
        &stale,
        &abandoned[7],
        layout.slices,
    );
    drop(leader);
    drop(prior);

    let accept = match votes {
        NewVotes::Bridge => bridge,
        NewVotes::Joiner => joiner,
        NewVotes::Both => 7,
    };
    let next = d.reopen(new, accept, 0);
    let mut leader = Leader::elect_layout(d.cfg, 3, next.clone(), layout).unwrap();
    assert_eq!(leader.head().slot, 8);
    flush(&next);
    let chosen = window(&leader, ids(300), 50, 2);
    let offer = leader.prepare_cut(CutMode::InlineSeal, &chosen).unwrap();
    assert_eq!(leader.publish_cut(offer), Err(Failure::Unknown));
    let proposal = pending(&next, accept & new);
    for bit in [bridge, joiner] {
        let r = next.peers[bit.trailing_zeros() as usize].lock().unwrap();
        let s = r.snapshot().unwrap();
        assert_eq!(s.head.slot, 8);
        if accept & bit != 0 {
            assert_eq!(s.pending.as_ref(), Some(&proposal));
            stored(&r, &proposal, &chosen[7], layout.slices);
        } else {
            assert!(s.pending.is_none());
        }
    }
    assert_eq!(pending(&next, leaver), stale);
    assert_ne!(proposal, stale);
    let (wanted, chosen, selected, excluded) = if votes == NewVotes::Bridge {
        (stale, abandoned, ids(200), 50..58)
    } else {
        (proposal, chosen, ids(300), 30..38)
    };
    drop(leader);
    drop(next);

    let survivors = d.reopen(leaver | joiner, 7, 7);
    let mut recovered = Leader::elect_layout(d.cfg, 4, survivors.clone(), layout).unwrap();
    assert_eq!(*recovered.head(), wanted);
    let mut prefix_outcomes = Vec::new();
    for chunk in prefix.chunks(4) {
        let batch = recovered.certify(Mode::Ordered, chunk).unwrap();
        assert_eq!(batch.reused, vec![true; chunk.len()]);
        prefix_outcomes.extend(batch.outcomes);
    }
    assert_eq!(prefix_outcomes, prefix_batch.outcomes);
    let mut chosen_outcomes = Vec::new();
    for chunk in chosen.chunks(4) {
        let batch = recovered.certify(Mode::Ordered, chunk).unwrap();
        assert_eq!(batch.reused, vec![true; chunk.len()]);
        chosen_outcomes.extend(batch.outcomes);
    }
    assert_eq!(
        chosen_outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (9..=16).collect::<Vec<_>>()
    );
    assert!(
        chosen_outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    let cut = view_of(&recovered);
    assert_eq!(cut.cut.through, 16);
    let Answer::Feed(page) = recovered.read(0, Read::Feed(cut, None, 32)).unwrap() else {
        panic!("feed")
    };
    let requests = page.items.iter().map(|d| d.request).collect::<Vec<_>>();
    assert_eq!(requests, [ids(100), selected].concat());
    assert!(
        page.items
            .iter()
            .flat_map(|d| &d.changes)
            .all(|c| !excluded.contains(&c.key)),
        "no losing proposal enters the feed"
    );
    flush(&survivors);
    drop(recovered);
    drop(survivors);

    let mut reopened = Leader::elect_layout(d.cfg, 5, d.reopen(7, 7, 7), layout).unwrap();
    assert_eq!(*reopened.head(), wanted);
    for (txs, outcomes) in [
        (&prefix, prefix_batch.outcomes.as_slice()),
        (&chosen, chosen_outcomes.as_slice()),
    ] {
        for (chunk, want) in txs.chunks(4).zip(outcomes.chunks(4)) {
            let batch = reopened.certify(Mode::Ordered, chunk).unwrap();
            assert_eq!(batch.reused, vec![true; chunk.len()]);
            assert_eq!(batch.outcomes.as_slice(), want);
        }
    }
    assert_eq!(reopened.head().slot, 16);
}

#[test]
fn losing_the_bridge_between_two_full_competing_ballots_preserves_the_newer_choice() {
    for old in [3u8, 5, 6] {
        for new in [3u8, 5, 6].into_iter().filter(|&q| q != old) {
            losing_bridge_case(old, new, QuorumLayout::default(), NewVotes::Both);
        }
    }
}
