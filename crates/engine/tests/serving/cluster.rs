use super::{bytes, us};
use qoredb::handoff::owner::digest;
use qoredb::quorum::live::{self, Capacity, Learner, Window};
use qoredb::quorum::*;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Deserialize)]
enum Proposal {
    Accept(Head, Command),
    StageRun(Head, Vec<Command>),
}

#[derive(Deserialize)]
struct Envelope {
    call: Proposal,
}

#[derive(Default, Serialize)]
pub struct Meter {
    pub calls: u64,
    pub bytes: u64,
    pub occupied: [u64; 3],
    pub voting: [u64; 3],
    pub learning: [u64; 3],
    pub donor: [u64; 3],
}

struct Peers {
    voters: [Mutex<Option<Replica>>; 3],
    meter: Mutex<Meter>,
    proposals: Mutex<Vec<Vec<u8>>>,
}

#[derive(Clone)]
pub struct Link(Arc<Peers>);

impl Network for Link {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let mut guard = self.0.voters[id as usize].lock().unwrap();
        let voter = guard.as_mut()?;
        let start = Instant::now();
        let response = voter.handle(p.clone());
        let elapsed = us(start);
        drop(guard);
        if id == 2 && p.is_accept() {
            self.0
                .proposals
                .lock()
                .unwrap()
                .push(serde_json::to_vec(p).unwrap());
        }
        let charge = bytes(p) + bytes(&response);
        let mut traffic = self.0.meter.lock().unwrap();
        traffic.calls += 1;
        traffic.bytes += charge;
        traffic.occupied[id as usize] += elapsed;
        if p.is_accept() {
            traffic.voting[id as usize] += elapsed;
        }
        if p.is_learning() {
            traffic.learning[id as usize] += elapsed;
        }
        Some(response)
    }
}

pub type Service = Leader<Link>;

#[derive(Serialize)]
pub struct Position {
    pub snap: Snapshot,
    pub projection: Projection,
}

#[derive(Serialize)]
pub struct Transfer {
    pub before: Head,
    pub through: Head,
    pub window: Window,
    pub sizes: Vec<usize>,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct Switched {
    pub config: Config,
    pub learner: Snapshot,
    pub pair: [Snapshot; 2],
    pub elapsed_us: u64,
}

impl Link {
    pub fn create(root: &Path) -> (Self, Config, Service) {
        let config = live::bootstrap(root, [10, 20, 30]).unwrap();
        Self::start(root, config)
    }

    pub(super) fn start(root: &Path, config: Config) -> (Self, Config, Service) {
        let link = Self(Arc::new(Peers {
            voters: std::array::from_fn(|i| {
                Mutex::new(Some(
                    Replica::open(&root.join(i.to_string()), config, i as u8).unwrap(),
                ))
            }),
            meter: Mutex::default(),
            proposals: Mutex::default(),
        }));
        let leader = Leader::elect(config, 1, link.clone()).unwrap();
        (link, config, leader)
    }

    pub(super) fn with<R>(&self, id: usize, f: impl FnOnce(&mut Replica) -> R) -> R {
        f(self.0.voters[id].lock().unwrap().as_mut().unwrap())
    }

    pub fn enable(&self, mode: Publication) {
        for i in 0..3 {
            self.with(i, |r| r.use_publication(mode).unwrap());
        }
    }

    pub fn reopen(&self, root: &Path, cfg: Config, mode: Publication) -> Service {
        for peer in &self.0.voters {
            drop(peer.lock().unwrap().take().unwrap())
        }
        for (i, peer) in self.0.voters.iter().enumerate() {
            let r = Replica::open(&root.join(i.to_string()), cfg, i as u8).unwrap();
            *peer.lock().unwrap() = Some(r);
        }
        self.enable(mode);
        Leader::elect(cfg, 2, self.clone()).unwrap()
    }

    pub fn positions<const N: usize>(&self, ids: [usize; N]) -> [Position; N] {
        ids.map(|i| {
            self.with(i, |r| Position {
                snap: r.snapshot().unwrap(),
                projection: r.projection().unwrap(),
            })
        })
    }

    pub fn flush(&self) -> [u64; 3] {
        std::thread::scope(|scope| {
            let jobs = [0, 1, 2].map(|id| {
                scope.spawn(move || {
                    let mut m = self.0.voters[id].lock().unwrap();
                    let Some(r) = m.as_mut() else { return 0 };
                    let start = Instant::now();
                    r.flush_projection().unwrap();
                    us(start)
                })
            });
            jobs.map(|job| job.join().unwrap())
        })
    }

    pub fn copy(&self, t: &mut Learner, ceiling: u64) -> Transfer {
        let base = t.base().unwrap();
        let before = base.head.clone();
        let room = Capacity {
            available_bytes: 4 * 1048576,
            incoming_bytes: 2 * 1048576,
            installs: 4,
            arrivals: 2,
        };
        let mut duty = [0; 3];
        let window = {
            let a = self.0.voters[1].lock().unwrap();
            let one = Instant::now();
            let b = self.0.voters[2].lock().unwrap();
            let two = Instant::now();
            let cut = Window::prefix(
                [a.as_ref().unwrap(), b.as_ref().unwrap()],
                base,
                0,
                room,
                ceiling,
            )
            .unwrap()
            .unwrap();
            duty[1] = us(one);
            duty[2] = us(two);
            cut
        };
        t.begin(&window).unwrap();
        let pieces: Vec<_> = (before.slot + 1..=window.through().slot)
            .map(|slot| {
                self.with(1, |r| {
                    let start = Instant::now();
                    let piece = r.export(&window, slot, false).unwrap();
                    duty[1] += us(start);
                    piece
                })
            })
            .collect();
        {
            let mut meter = self.0.meter.lock().unwrap();
            for (total, delta) in meter.donor.iter_mut().zip(duty) {
                *total += delta
            }
        }
        let size = bytes(&window) + pieces.iter().map(bytes).sum::<u64>();
        let through = t.install_run(&pieces).unwrap();
        assert_eq!(through, *window.through());
        Transfer {
            before,
            through,
            window,
            sizes: pieces.iter().map(|p| p.bytes().unwrap()).collect(),
            bytes: size,
        }
    }

    pub fn switch(&self, root: &Path, mode: Publication, t: Learner) -> (Service, Switched) {
        let learner = t.snapshot().unwrap();
        drop(self.0.voters[0].lock().unwrap().take().unwrap());
        std::fs::remove_dir_all(root.join("0")).unwrap();
        let start = Instant::now();
        let (config, mut r) = {
            let (mut a, mut b) = (
                self.0.voters[1].lock().unwrap(),
                self.0.voters[2].lock().unwrap(),
            );
            live::promote([a.as_mut().unwrap(), b.as_mut().unwrap()], t).unwrap()
        };
        r.use_publication(mode).unwrap();
        *self.0.voters[0].lock().unwrap() = Some(r);
        drop(self.0.voters[1].lock().unwrap().take().unwrap());
        let leader = Leader::elect(config, 1, self.clone()).unwrap();
        let elapsed_us = us(start);
        let pair = [0, 2].map(|i| self.with(i, |r| r.snapshot().unwrap()));
        assert!(
            pair.iter()
                .all(|s| s.head == learner.head && s.pending.is_none())
        );
        (
            leader,
            Switched {
                config,
                learner,
                pair,
                elapsed_us,
            },
        )
    }

    pub fn take(&self) -> Meter {
        std::mem::take(&mut self.0.meter.lock().unwrap())
    }

    pub fn preimages(&self, genesis: Head, tip: &Head) -> Vec<String> {
        let mut head = genesis;
        let mut out = vec![];
        for raw in self.0.proposals.lock().unwrap().iter() {
            let env: Envelope = serde_json::from_slice(raw).unwrap();
            let (prior, commands) = match env.call {
                Proposal::Accept(p, c) => (p, vec![c]),
                Proposal::StageRun(p, v) => (p, v),
            };
            assert_eq!(prior, head);
            for cmd in commands {
                let raw = serde_json::to_string(&(&head, &cmd)).unwrap();
                head.slot += 1;
                if matches!(
                    cmd.request.action,
                    qoredb::handoff::branches::Action::Policy(_)
                ) {
                    head.policy = head.slot;
                }
                head.digest = digest(&raw);
                out.push(raw);
            }
        }
        assert_eq!(head, *tip);
        out
    }
}
