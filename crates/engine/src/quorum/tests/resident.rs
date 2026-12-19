use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn packet(cfg: Config, member: u8, term: u64, call: Call) -> Packet {
    Packet {
        config: cfg,
        member,
        term,
        call,
    }
}

fn promises<const N: usize>(cfg: Config, term: u64, members: [u8; N]) -> Vec<Packet> {
    members
        .into_iter()
        .map(|m| packet(cfg, m, term, Call::Promise))
        .collect()
}

fn snapshot(net: &TestNet, i: usize) -> Snapshot {
    net.peers[i].lock().unwrap().snapshot().unwrap()
}

fn fails<T>(result: Result<T>, failure: Failure) -> bool {
    matches!(result, Err(f) if f == failure)
}

fn cut<N: Network>(l: &Leader<N>) -> View {
    let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
        panic!()
    };
    v
}

struct Link<'a, N: Network>(&'a N);

impl<N: Network> Network for Link<'_, N> {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.0.send(id, p)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        self.0.scatter(packets)
    }
    fn boundary(&self, phase: Boundary) {
        self.0.boundary(phase);
    }
}

struct Gate {
    net: TestNet,
    entered: mpsc::SyncSender<u8>,
    release: Mutex<mpsc::Receiver<()>>,
    stalled: AtomicBool,
    calls: AtomicUsize,
}

impl Network for Gate {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if id == 2 && p.term == 1 && !self.stalled.swap(true, Ordering::SeqCst) {
            let _ = self.entered.send(id);
            let release = self.release.lock().unwrap();
            let _ = release.recv_timeout(Duration::from_secs(10));
        }
        self.net.send(id, p)
    }
}

#[test]
fn stalled_lane_refuses_claims_releases_and_preserves_slots() {
    fixture(|cfg, net, _| {
        let sparse = TestNet {
            mask: 6,
            ..net.clone()
        };
        let (enter_tx, enter_rx) = mpsc::sync_channel(1);
        let (free_tx, free_rx) = mpsc::channel();
        let gate = Gate {
            net,
            entered: enter_tx,
            release: Mutex::new(free_rx),
            stalled: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        };
        thread::scope(|scope| {
            let resident = Resident::new(scope, &gate).unwrap();
            let link = Link(&resident);
            thread::scope(|inner| {
                let job = inner.spawn(move || link.scatter(promises(cfg, 1, [2, 0, 1])));
                assert_eq!(enter_rx.recv_timeout(Duration::from_secs(5)).unwrap(), 2);
                assert!(!job.is_finished());
                let probe = packet(cfg, 0, 1, Call::Inspect);
                assert!(resident.send(0, &probe).is_none());
                assert!(fails(
                    resident.scatter(vec![probe.clone(), packet(cfg, 1, 1, Call::Inspect)]),
                    Failure::Unavailable
                ));
                free_tx.send(()).unwrap();
                let got = job.join().unwrap().unwrap();
                assert_eq!(got.len(), 3);
                for (wanted, reply) in [2u8, 0, 1].into_iter().zip(got) {
                    let reply = reply.unwrap();
                    assert_eq!((reply.member, reply.term), (wanted, 1));
                }
            });
            let again = resident.scatter(promises(cfg, 2, [1, 0, 2])).unwrap();
            for (wanted, reply) in [1u8, 0, 2].into_iter().zip(again) {
                let reply = reply.unwrap();
                assert_eq!((reply.member, reply.term), (wanted, 2));
            }
            assert_eq!(gate.calls.load(Ordering::SeqCst), 6);
        });
        thread::scope(|scope| {
            let resident = Resident::new(scope, &sparse).unwrap();
            let got = resident.scatter(promises(cfg, 3, [1, 0, 2])).unwrap();
            assert_eq!(got.len(), 3);
            assert_eq!(got[0].as_ref().unwrap().member, 1);
            assert!(got[1].is_none());
            assert_eq!(got[2].as_ref().unwrap().member, 2);
            let terms: Vec<_> = got.iter().flatten().map(|r| r.term).collect();
            assert_eq!(terms, [3, 3]);
        });
    });
}

#[test]
fn malformed_scatter_inputs_never_reach_voters() {
    fixture(|cfg, net, _| {
        let bad = [
            vec![],
            vec![packet(cfg, 0, 1, Call::Promise)],
            (0..4u8)
                .map(|i| packet(cfg, i % 3, 1, Call::Promise))
                .collect(),
            promises(cfg, 1, [0, 0]),
            promises(cfg, 1, [0, 1, 1]),
            vec![
                packet(cfg, 0, 1, Call::Promise),
                packet(cfg, 3, 1, Call::Promise),
            ],
        ];
        thread::scope(|scope| {
            let resident = Resident::new(scope, &net).unwrap();
            for packets in &bad {
                assert!(fails(resident.scatter(packets.clone()), Failure::Invalid));
            }
        });
        for packets in &bad {
            assert!(fails(net.scatter(packets.clone()), Failure::Invalid));
        }
        for peer in net.peers.iter() {
            let r = peer.lock().unwrap();
            let s = r.snapshot().unwrap();
            assert_eq!((s.term, s.head.slot, s.work.promises), (0, 0, 0));
        }
    });
}

#[derive(Clone, Copy)]
enum Fault {
    Short,
    Long,
    Duplicate,
    WrongTerm,
    WrongMember,
    MissingOne,
    MissingTwo,
}

struct Judge {
    net: TestNet,
    fault: Fault,
}

impl Network for Judge {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.net.send(id, p)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Result<Vec<Option<Response>>> {
        match self.fault {
            Fault::Short => {
                let mut out = self.net.scatter(packets)?;
                out.pop();
                Ok(out)
            }
            Fault::Long => {
                let extra = self.net.send(0, &packets[0]);
                let mut out = self.net.scatter(packets)?;
                out.push(extra);
                Ok(out)
            }
            Fault::Duplicate => {
                let p = &packets[0];
                Ok(vec![
                    self.net.send(0, p),
                    self.net.send(0, p),
                    self.net.send(0, p),
                ])
            }
            Fault::WrongTerm => {
                let mut out = self.net.scatter(packets)?;
                for r in out.iter_mut().skip(1).flatten() {
                    r.term += 1;
                }
                Ok(out)
            }
            Fault::WrongMember => {
                let mut out = self.net.scatter(packets)?;
                for (i, r) in out.iter_mut().enumerate().skip(1) {
                    if let Some(r) = r {
                        r.member = if i == 1 { 2 } else { 1 };
                    }
                }
                Ok(out)
            }
            Fault::MissingOne => {
                let mut out = self.net.scatter(packets)?;
                out[2] = None;
                Ok(out)
            }
            Fault::MissingTwo => {
                let mut out = self.net.scatter(packets)?;
                for r in out.iter_mut().skip(1) {
                    *r = None;
                }
                Ok(out)
            }
        }
    }
}

#[test]
fn malformed_scatter_results_cannot_manufacture_a_majority() {
    for fault in [Fault::Short, Fault::Long] {
        fixture(|cfg, net, _| {
            assert!(fails(
                Leader::elect(cfg, 1, Judge { net, fault }),
                Failure::Corrupt
            ));
        });
    }
    for fault in [
        Fault::Duplicate,
        Fault::WrongTerm,
        Fault::WrongMember,
        Fault::MissingTwo,
    ] {
        fixture(|cfg, net, _| {
            assert!(fails(
                Leader::elect(cfg, 1, Judge { net, fault }),
                Failure::NoQuorum
            ));
        });
    }
    fixture(|cfg, net, _| {
        let judge = Judge {
            net,
            fault: Fault::MissingOne,
        };
        assert!(Leader::elect(cfg, 1, judge).is_ok());
    });
}

struct Faulty {
    net: TestNet,
    panic_member: u8,
    calls: AtomicUsize,
    panics: AtomicUsize,
}

impl Network for Faulty {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if id == self.panic_member {
            self.panics.fetch_add(1, Ordering::SeqCst);
            panic!("injected worker failure");
        }
        self.net.send(id, p)
    }
}

fn faulty_net(net: TestNet, panic_member: u8) -> Faulty {
    Faulty {
        net,
        panic_member,
        calls: AtomicUsize::new(0),
        panics: AtomicUsize::new(0),
    }
}

#[test]
fn failed_worker_poisons_only_its_channel_and_joins() {
    fixture(|cfg, net, _| {
        let backup = net.clone();
        let faulty = faulty_net(net, 1);
        thread::scope(|scope| {
            let resident = Resident::new(scope, &faulty).unwrap();
            assert!(fails(
                resident.scatter(promises(cfg, 1, [0, 1, 2])),
                Failure::Unavailable
            ));
            assert_eq!(faulty.panics.load(Ordering::SeqCst), 1);
            assert!(fails(
                resident.scatter(promises(cfg, 2, [0, 1])),
                Failure::Unavailable
            ));
            assert_eq!(faulty.panics.load(Ordering::SeqCst), 1);
            let before = faulty.calls.load(Ordering::SeqCst);
            assert!(fails(
                resident.scatter(promises(cfg, 2, [1, 2])),
                Failure::Unavailable
            ));
            assert_eq!(faulty.calls.load(Ordering::SeqCst), before);
            drop(resident);
        });
        let direct = faulty_net(backup, 0);
        thread::scope(|scope| {
            let resident = Resident::new(scope, &direct).unwrap();
            let caught = catch_unwind(AssertUnwindSafe(|| {
                resident.send(0, &packet(cfg, 0, 3, Call::Promise));
            }));
            assert!(caught.is_err());
            assert_eq!(direct.panics.load(Ordering::SeqCst), 1);
            assert!(fails(
                resident.scatter(promises(cfg, 3, [0, 2])),
                Failure::Unavailable
            ));
            assert!(
                resident
                    .send(2, &packet(cfg, 2, 3, Call::Promise))
                    .is_none()
            );
            drop(resident);
        });
    });
}

struct Counter {
    net: TestNet,
    inspects: AtomicUsize,
    reads: AtomicUsize,
}

impl Network for Counter {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        match p.call {
            Call::Inspect => self.inspects.fetch_add(1, Ordering::SeqCst),
            Call::Read(_, _, Read::View(..)) => self.reads.fetch_add(1, Ordering::SeqCst),
            _ => 0,
        };
        self.net.send(id, p)
    }
}

#[test]
fn partial_learn_run_policy_and_fresh_term_barriers() {
    fixture(|cfg, net, _| {
        let partial = TestNet {
            learn: 1,
            ..net.clone()
        };
        let batch = thread::scope(|scope| -> Vec<Transaction> {
            let resident = Resident::new(scope, &partial).unwrap();
            let mut l = Leader::elect(cfg, 1, Link(&resident)).unwrap();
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
            drop(resident);
            batch
        });
        assert_eq!(snapshot(&net, 0).head.slot, 4);
        assert_eq!(snapshot(&net, 1).head.slot, 0);
        let watched = Counter {
            net: net.clone(),
            inspects: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
        };
        thread::scope(|scope| {
            let resident = Resident::new(scope, &net).unwrap();
            let mut l = Leader::elect(cfg, 2, Link(&resident)).unwrap();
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
            let mut deny = write(cut(&l), 91);
            deny.request.action = Action::Policy(branches::Rule::Deny(2, true));
            l.commit(&deny).unwrap();
            assert_eq!(
                l.point(&mut old, 2, Select::Latest),
                Err(Failure::Rejected(branches::Error::Stale))
            );
            drop(l);
            drop(resident);
            let fresh = Resident::new(scope, &watched).unwrap();
            let current = Leader::elect(cfg, 3, Link(&fresh)).unwrap();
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
            let fenced = fresh.send(0, &packet(cfg, 0, 2, Call::Promise)).unwrap();
            assert!(fenced.fenced());
            let after = snapshot(&net, 0);
            assert_eq!(
                (after.term, after.head.slot, after.work.promises),
                (3, 5, before.work.promises)
            );
        });
    });
}
