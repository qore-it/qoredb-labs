use super::*;
use crate::quorum::tests::fixture;
use std::thread;

fn offer<N: Network>(cfg: Config, l: &Leader<N>, term: u64) -> Packet {
    let mut tx = l.begin(0, 0, 70).unwrap();
    tx.put(1, 1, "parcel").unwrap();
    Packet {
        config: cfg,
        term,
        member: 0,
        call: Call::Offer(l.head().clone(), CutMode::InlineSeal, vec![tx.input]),
    }
}

#[test]
fn cancel_does_not_free_or_revive_a_delayed_copy() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut s = Source::new().unwrap();
        let p = offer(cfg, &l, 1);
        let (_, notices) = s.stage(&p).unwrap();
        let (old, data) = s.copy(&notices[1]).unwrap();
        assert_eq!(s.retire(&notices[1], false), Err(Failure::Stale));
        s.cancel();
        assert_eq!(s.receive(&old, &data).unwrap_err(), Failure::Stale);
        assert_eq!(s.copy(&notices[2]).unwrap_err(), Failure::Stale);
        for notice in &notices {
            assert!(matches!(s.stage(&p), Err(Failure::Unavailable)));
            s.retire(notice, false).unwrap();
            assert_eq!(s.retire(notice, false), Err(Failure::Stale));
        }
        let (_, fresh) = s.stage(&p).unwrap();
        assert_ne!(notices[1], fresh[1]);
        assert_eq!(s.receive(&old, &data).unwrap_err(), Failure::Stale);
        assert_eq!(s.retire(&notices[0], false), Err(Failure::Stale));
        let (header, bytes) = s.copy(&fresh[1]).unwrap();
        assert_eq!(bytes, data);
        assert_eq!(s.receive(&header, &bytes).unwrap().member, 1);
        assert_eq!(s.receive(&header, &bytes).unwrap_err(), Failure::Stale);
        s.retire(&fresh[1], true).unwrap();
        s.abort_completed().unwrap();
        s.available().unwrap();
    });
}

#[test]
fn rejects_changed_envelope_body_and_oversize_before_dispatch() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net).unwrap();
        let mut s = Source::new().unwrap();
        let mut p = offer(cfg, &l, 1);
        let (_, grants) = s.stage(&p).unwrap();
        for i in [0, 4, 6, 8, 24, 32, 40, 48, 56, 64, 72, 103] {
            let mut bad = grants[0];
            bad[i] ^= 8;
            assert!(s.copy(&bad).is_err());
        }
        let mut bad = grants[0];
        bad[5] = 255;
        assert!(s.copy(&bad).is_err());
        let (header, mut data) = s.copy(&grants[0]).unwrap();
        assert!(s.copy(&grants[0]).is_err());
        assert_eq!(
            s.receive(&header, &data[1..]).unwrap_err(),
            Failure::Corrupt
        );
        data[2] ^= 1;
        assert_eq!(s.receive(&header, &data).unwrap_err(), Failure::Corrupt);
        s.abort_completed().unwrap();
        if let Call::Offer(head, _, _) = &mut p.call {
            head.digest = "a".repeat(BODY_LIMIT);
        }
        assert!(matches!(s.stage(&p), Err(Failure::Limit)));
        s.available().unwrap();
    });
}

#[test]
fn newer_term_refuses_materialized_old_offer() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut s = Source::new().unwrap();
        let (_, notices) = s.stage(&offer(cfg, &l, 1)).unwrap();
        let (pedigree, data) = s.copy(&notices[0]).unwrap();
        let now = Leader::elect(cfg, 2, net.clone()).unwrap();
        let p = s.receive(&pedigree, &data).unwrap();
        assert!(net.send(0, &p).unwrap().fenced());
        assert_eq!(now.head(), l.head());
        s.retire(&notices[0], true).unwrap();
    });
}

#[derive(Default)]
struct Seen {
    ask: u8,
    transfers: Mutex<Vec<Transfer>>,
}
impl Observer for Seen {
    fn requests(&self, id: u8, _: &[u8; 104]) -> bool {
        self.ask & (1 << id) != 0
    }
    fn record(&self, t: Transfer) {
        self.transfers.lock().unwrap().push(t);
    }
}

#[test]
fn missing_pull_is_not_a_vote_or_a_permanent_claim() {
    fixture(|cfg, net, _| {
        thread::scope(|scope| {
            let sink = Seen::default();
            let c = Courier::new(Resident::new(scope, &net).unwrap(), Mode::Fetch, &sink).unwrap();
            let l = Leader::elect(cfg, 1, c).unwrap();
            let group = [l.begin(0, 0, 40).unwrap()];
            for _ in 0..2 {
                assert!(matches!(
                    l.prepare_cut(CutMode::InlineSeal, &group),
                    Err(Failure::NoQuorum)
                ));
                assert_eq!(l.begin(0, 0, 41).unwrap().view().cut.through, 0);
            }
        })
    });
}

#[test]
fn early_loss_and_same_term_policy_change_reject_old_cut() {
    fixture(|cfg, net, _| {
        for node in net.peers.iter() {
            node.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        thread::scope(|scope| {
            let sink = Seen {
                ask: 2,
                ..Seen::default()
            };
            let c = Courier::new(Resident::new(scope, &net).unwrap(), Mode::Fetch, &sink).unwrap();
            let mut l = Leader::elect(cfg, 1, c).unwrap();
            let mut tx = l.begin(0, 0, 99).unwrap();
            tx.put(2, 1, "hidden").unwrap();
            let base = tx.view().clone();
            let hold = l.prepare_cut(CutMode::InlineSeal, &[tx]).unwrap();
            let command = Command {
                actor: 0,
                request: Request {
                    id: 7,
                    base,
                    action: branches::Action::Policy(branches::Rule::Deny(2, true)),
                },
            };
            l.commit(&command).unwrap();
            assert_eq!(l.publish_cut(hold), Err(Failure::Stale));
            let mut next = l.begin(0, 0, 100).unwrap();
            assert_eq!(
                l.point(&mut next, 2, Select::Latest),
                Err(Failure::Rejected(branches::Error::Forbidden))
            );
            let seen = sink.transfers.lock().unwrap();
            let offer = seen.iter().find(|x| x.body_bytes > 0).unwrap();
            assert_eq!((offer.requested, offer.copied, offer.retired), (2, 3, 7));
            assert!(seen.windows(2).all(|two| two[0].sequence < two[1].sequence));
        })
    });
}
