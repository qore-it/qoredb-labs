use super::support::*;
use super::*;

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

#[test]
fn losing_the_bridge_between_two_full_competing_ballots_preserves_the_newer_choice() {
    for old in [3u8, 5, 6] {
        for new in [3u8, 5, 6].into_iter().filter(|&q| q != old) {
            let d = Domain::new();
            let leaver = old & !new;
            let joiner = new & !old;
            let bridge = old & new;
            let first = d.reopen(old, 7, 7);
            let mut leader = Leader::elect(d.cfg, 1, first.clone()).unwrap();
            let prefix = window(&leader, ids(100), 10, 0);
            publish_checked(&mut leader, &prefix, 1);
            flush(&first);
            drop(leader);
            drop(first);

            let prior = d.reopen(old, leaver, 0);
            let mut leader = Leader::elect(d.cfg, 2, prior.clone()).unwrap();
            let abandoned = window(&leader, ids(200), 30, 1);
            let offer = leader.prepare_cut(CutMode::InlineSeal, &abandoned).unwrap();
            assert_eq!(leader.publish_cut(offer), Err(Failure::Unknown));
            let stale = pending(&prior, leaver);
            drop(leader);
            drop(prior);

            let next = d.reopen(new, 7, 0);
            let mut leader = Leader::elect(d.cfg, 3, next.clone()).unwrap();
            assert_eq!(leader.head().slot, 8);
            flush(&next);
            let chosen = window(&leader, ids(300), 50, 2);
            let offer = leader.prepare_cut(CutMode::InlineSeal, &chosen).unwrap();
            assert_eq!(leader.publish_cut(offer), Err(Failure::Unknown));
            let wanted = pending(&next, joiner);
            assert_eq!(pending(&next, bridge), wanted);
            assert_eq!(pending(&next, leaver), stale);
            assert_ne!(wanted, stale);
            drop(leader);
            drop(next);

            let survivors = d.reopen(leaver | joiner, 7, 7);
            let mut recovered = Leader::elect(d.cfg, 4, survivors.clone()).unwrap();
            assert_eq!(*recovered.head(), wanted);
            for chunk in chosen.chunks(4) {
                let batch = recovered.certify(Mode::Ordered, chunk).unwrap();
                assert_eq!(batch.reused, [true; 4]);
            }
            let cut = view_of(&recovered);
            let Answer::Feed(page) = recovered.read(0, Read::Feed(cut, None, 32)).unwrap() else {
                panic!("feed")
            };
            let requests = page.items.iter().map(|d| d.request).collect::<Vec<_>>();
            assert_eq!(requests, [ids(100), ids(300)].concat());
            flush(&survivors);
            drop(recovered);
            drop(survivors);
            let reopened = Leader::elect(d.cfg, 5, d.reopen(7, 7, 7)).unwrap();
            assert_eq!(*reopened.head(), wanted);
        }
    }
}
