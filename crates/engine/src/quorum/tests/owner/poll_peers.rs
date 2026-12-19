use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Duration;

struct Gate {
    net: TestNet,
    entered: mpsc::SyncSender<u8>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Network for Gate {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let _ = self.entered.send(id);
        {
            let rx = self.release.lock().unwrap();
            let _ = rx.recv_timeout(Duration::from_secs(10));
        }
        self.net.send(id, p)
    }
}

#[test]
fn stalled_poll_peers_handshake_posts_all_three_before_progress() {
    fixture(|cfg, net, _| {
        let (entered_tx, entered_rx) = mpsc::sync_channel(3);
        let (free_tx, free_rx) = mpsc::channel();
        let gate = Gate {
            net: net.clone(),
            entered: entered_tx,
            release: Mutex::new(free_rx),
        };
        let probe = Probe::new(&net);
        thread::scope(|scope| {
            let peers = PollPeers::new(scope, &gate).unwrap();
            let owner = Owner::new(&probe, peers, Duration::from_secs(10)).unwrap();
            let mut job = owner.start(promises(cfg, 1, &[2, 0, 1])).unwrap();
            let mut seen = [0u8; 3];
            for id in &mut seen {
                *id = entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            seen.sort();
            assert_eq!(seen, [0, 1, 2]);
            assert!(matches!(job.try_complete(), Ok(None)));
            assert_eq!(probe.sends(), 0);
            for _ in 0..3 {
                free_tx.send(()).unwrap();
            }
            let got = finish(&mut job).unwrap();
            assert_eq!(got.len(), 3);
            for (wanted, reply) in [2u8, 0, 1].into_iter().zip(got) {
                let reply = reply.expect("response");
                assert_eq!((reply.member, reply.term), (wanted, 1));
            }
            drop(job);
            let stats = owner.stats().unwrap();
            assert_eq!(
                (
                    stats.issued,
                    stats.completed,
                    stats.outstanding,
                    stats.fenced,
                ),
                (3, 3, 0, false)
            );
        });
        assert_eq!(probe.sends(), 0);
    });
}

#[test]
fn cancelled_accepts_are_adopted_not_counted_as_undone() {
    fixture(|cfg, net, _| {
        let leader = Leader::elect(cfg, 1, net.clone()).unwrap();
        let cmd = write(view(&leader), 70);
        let next = leader.head().advance(&cmd).unwrap();
        let (entered, arrivals) = mpsc::sync_channel(3);
        let (free, release) = mpsc::channel();
        let gate = Gate {
            net: TestNet {
                mask: 3,
                ..net.clone()
            },
            entered,
            release: Mutex::new(release),
        };
        thread::scope(|scope| {
            let peers = PollPeers::new(scope, &gate).unwrap();
            let owner = Owner::new(&gate, peers, Duration::from_secs(10)).unwrap();
            let requests = (0..3)
                .map(|id| packet(cfg, id, 1, Call::Accept(leader.head().clone(), cmd.clone())))
                .collect();
            let pending = owner.start(requests).unwrap();
            for _ in 0..3 {
                arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            pending.cancel();
            assert!(!owner.drain().unwrap());
            assert_eq!(owner.stats().unwrap().outstanding, 3);
            assert!(owner.send(0, &packet(cfg, 0, 1, Call::Inspect)).is_none());
            assert!(matches!(
                owner.start(promises(cfg, 2, &[0, 1])),
                Err(Failure::Unavailable)
            ));
            for _ in 0..3 {
                free.send(()).unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while !owner.drain().unwrap() {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            let stats = owner.stats().unwrap();
            assert_eq!(
                (
                    stats.issued,
                    stats.completed,
                    stats.cancelled,
                    stats.discarded
                ),
                (3, 3, 3, 3)
            );
        });
        for i in 0..2 {
            let s = snapshot(&net, i);
            assert_eq!(s.pending.as_ref(), Some(&next));
            assert_eq!(s.head.slot, 0);
        }
        assert!(matches!(
            leader.read(0, Read::View(0, None)),
            Err(Failure::NoQuorum)
        ));
        let mut after = Leader::elect(cfg, 2, net).unwrap();
        assert_eq!(after.head(), &next);
        assert_eq!(after.commit(&cmd).unwrap().sequence, 1);
        assert_eq!(after.head(), &next);
    });
}

#[test]
fn poll_peers_member_loss_is_terminal_none_and_releases_credit() {
    fixture(|cfg, net, _| {
        let partial = TestNet {
            mask: 3,
            ..net.clone()
        };
        thread::scope(|scope| {
            let peers = PollPeers::new(scope, &partial).unwrap();
            let owner = Owner::new(&partial, peers, Duration::from_secs(10)).unwrap();
            let mut job = owner.start(promises(cfg, 1, &[2, 0, 1])).unwrap();
            let got = finish(&mut job).unwrap();
            assert_eq!(got.len(), 3);
            assert!(got[0].is_none());
            assert_eq!(got[1].as_ref().unwrap().member, 0);
            assert_eq!(got[2].as_ref().unwrap().member, 1);
            drop(job);
            let stats = owner.stats().unwrap();
            assert_eq!(
                (
                    stats.issued,
                    stats.completed,
                    stats.outstanding,
                    stats.fenced,
                ),
                (3, 3, 0, false)
            );
            let mut next = owner.start(promises(cfg, 2, &[0, 1])).unwrap();
            let got = finish(&mut next).unwrap();
            assert_eq!(
                got.iter()
                    .map(|r| r.as_ref().unwrap().member)
                    .collect::<Vec<_>>(),
                [0, 1]
            );
            drop(next);
            assert_eq!(owner.stats().unwrap().outstanding, 0);
        });
    });
}

struct Watch {
    net: TestNet,
    inspects: AtomicUsize,
    reads: AtomicUsize,
}

impl Network for Watch {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        match p.call {
            Call::Inspect => self.inspects.fetch_add(1, Ordering::SeqCst),
            Call::Read(_, _, Read::View(..)) => self.reads.fetch_add(1, Ordering::SeqCst),
            _ => 0,
        };
        self.net.send(id, p)
    }
}

fn view_of<N: Network>(l: &Leader<N>) -> View {
    let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
        panic!()
    };
    v
}

fn snapshot(net: &TestNet, i: usize) -> Snapshot {
    net.peers[i].lock().unwrap().snapshot().unwrap()
}

#[test]
fn poll_peers_partial_learn_run_policy_and_changed_view_challenge() {
    fixture(|cfg, net, _| {
        let partial = TestNet {
            learn: 1,
            ..net.clone()
        };
        let batch = thread::scope(|scope| -> Vec<Transaction> {
            let peers = PollPeers::new(scope, &partial).unwrap();
            let owner = Owner::new(&partial, peers, Duration::from_secs(10)).unwrap();
            let mut l = Leader::elect(cfg, 1, &owner).unwrap();
            let batch: Vec<_> = (0..4u64)
                .map(|i| {
                    let mut t = l.begin(0, 0, 10 + i).unwrap();
                    t.put((40 + i) as u8, 5, "batch").unwrap();
                    t
                })
                .collect();
            assert_eq!(l.certify(Mode::Serial, &batch), Err(Failure::Unknown));
            assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
            assert_eq!(l.head().slot, 0);
            drop(l);
            drop(owner);
            batch
        });
        assert_eq!(snapshot(&net, 0).head.slot, 4);
        assert_eq!(snapshot(&net, 1).head.slot, 0);
        thread::scope(|scope| {
            let peers = PollPeers::new(scope, &net).unwrap();
            let owner = Owner::new(&net, peers, Duration::from_secs(10)).unwrap();
            let mut l = Leader::elect(cfg, 2, &owner).unwrap();
            assert_eq!(l.head().slot, 4);
            let saved = l.certify(Mode::Ordered, &batch).unwrap();
            assert_eq!(saved.reused, [true; 4]);
            assert_eq!(
                l.certify(Mode::Ordered, &batch).unwrap().outcomes,
                saved.outcomes
            );
            let mut changed = batch[0].clone();
            changed.put(60, 1, "changed").unwrap();
            assert_eq!(
                l.certify(Mode::Ordered, &[changed]),
                Err(Failure::Rejected(branches::Error::Mismatch))
            );
            assert_eq!(
                l.certify(Mode::Ordered, &batch).unwrap().outcomes,
                saved.outcomes
            );
            let mut old = l.begin(0, 0, 90).unwrap();
            let mut deny = write(view_of(&l), 91);
            deny.request.action = Action::Policy(branches::Rule::Deny(2, true));
            l.commit(&deny).unwrap();
            assert_eq!(
                l.point(&mut old, 2, Select::Latest),
                Err(Failure::Rejected(branches::Error::Stale))
            );
            drop(l);
            drop(owner);
        });
        let watched = Watch {
            net: net.clone(),
            inspects: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
        };
        thread::scope(|scope| {
            let peers = PollPeers::new(scope, &watched).unwrap();
            let owner = Owner::new(&watched, peers, Duration::from_secs(10)).unwrap();
            let current = Leader::elect(cfg, 3, &owner).unwrap();
            assert_eq!((current.head().slot, current.head().policy), (5, 5));
            watched.inspects.store(0, Ordering::SeqCst);
            watched.reads.store(0, Ordering::SeqCst);
            let mut late = current.begin_group(0, 0, &[71, 72]).unwrap();
            assert_eq!(watched.reads.load(Ordering::SeqCst), 2);
            assert!(watched.inspects.load(Ordering::SeqCst) >= 2);
            assert!(
                late.iter()
                    .all(|t| t.view().cut.through == 5 && t.view().policy == 5)
            );
            assert_eq!(
                current.point(&mut late[1], 2, Select::Latest),
                Err(Failure::Rejected(branches::Error::Forbidden))
            );
            let before = snapshot(&net, 0);
            let fenced = owner.send(0, &packet(cfg, 0, 2, Call::Promise)).unwrap();
            assert!(fenced.fenced());
            let after = snapshot(&net, 0);
            assert_eq!(
                (after.term, after.head.slot, after.work.promises),
                (3, 5, before.work.promises)
            );
            drop(current);
            drop(owner);
        });
    });
}
