use super::us;
use qoredb::quorum::live::{self, Capacity, Learner, Window};
use qoredb::quorum::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Default, Clone, Copy, Serialize, Debug)]
pub struct Traffic {
    calls: u64,
    bytes: u64,
    staged: u64,
    discarded: u64,
    plan: Option<ValidationWork>,
    plan_us: u64,
    voter_probes: u64,
    application_probes: u64,
}

#[derive(Default)]
struct Meter {
    traffic: Traffic,
    armed: Option<Boundary>,
    cut: Option<Boundary>,
    proposal: Option<Packet>,
}

struct State {
    members: [Mutex<Option<Replica>>; 3],
    meter: Mutex<Meter>,
}

#[derive(Clone)]
pub struct Link(Arc<State>);
pub type Service = Leader<Link>;

fn size(x: &impl Serialize) -> u64 {
    serde_json::to_vec(x).unwrap().len() as u64 + 4
}

impl Network for Link {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        let mut member = self.0.members[id as usize].lock().unwrap();
        let member = member.as_mut()?;
        let cut = {
            let mut m = self.0.meter.lock().unwrap();
            if p.is_accept() {
                m.traffic.staged += 1;
                if id == 2 {
                    m.proposal = Some(p.clone())
                }
            }
            if m.cut.is_some() {
                m.traffic.discarded += 1;
            }
            m.cut
        };
        if cut == Some(Boundary::Accepted) {
            return None;
        }
        let before = member.validation_probes();
        let time = Instant::now();
        let reply = member.handle(p.clone());
        let elapsed = us(time);
        let charged = member.validation_probes() - before;
        let mut m = self.0.meter.lock().unwrap();
        if let Some(work) = reply.validation_work() {
            assert_eq!(charged, work.probes);
            m.traffic.plan = Some(work);
            m.traffic.plan_us += elapsed;
        } else if p.is_accept() {
            m.traffic.voter_probes += charged;
        } else {
            m.traffic.application_probes += charged;
        }
        m.traffic.calls += 1;
        m.traffic.bytes += size(p) + size(&reply);
        if cut.is_some() { None } else { Some(reply) }
    }

    fn boundary(&self, b: Boundary) {
        let mut m = self.0.meter.lock().unwrap();
        if b == Boundary::Accepted {
            m.cut = m.armed
        }
    }
}

#[derive(Deserialize)]
enum Captured {
    StageRun(Head, Vec<Command>),
}

#[derive(Deserialize)]
struct PacketBody {
    call: Captured,
}

#[derive(Serialize)]
pub struct Recovery {
    pub boundary: Boundary,
    pub before: [Snapshot; 3],
    pub stopped: [Snapshot; 3],
    pub reopened: [Snapshot; 2],
    pub elected: [Snapshot; 2],
    pub recovered: Head,
    pub fenced: bool,
    pub elapsed_us: u64,
}

#[derive(Serialize)]
pub struct Switch {
    pub config: Config,
    pub runs: Vec<Head>,
    pub transfer: u64,
    pub replay_probes: u64,
    pub learner: Snapshot,
    pub pair: [Snapshot; 2],
    pub fenced: bool,
    pub elapsed_us: u64,
}

pub struct Subject {
    dir: tempfile::TempDir,
    link: Link,
    pub leader: Service,
    pub config: Config,
}

impl Subject {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("nodes");
        let config = live::bootstrap(&root, [10, 20, 30]).unwrap();
        let link = Link(Arc::new(State {
            members: std::array::from_fn(|i| {
                Mutex::new(Some(
                    Replica::open(&root.join(i.to_string()), config, i as u8).unwrap(),
                ))
            }),
            meter: Mutex::default(),
        }));
        let leader = Leader::elect(config, 1, link.clone()).unwrap();
        Self {
            dir,
            link,
            leader,
            config,
        }
    }

    pub fn take_traffic(&self) -> Traffic {
        std::mem::take(&mut self.link.0.meter.lock().unwrap().traffic)
    }

    pub fn proposal(&self, prior: &Head) -> Vec<Command> {
        let p = self.link.0.meter.lock().unwrap().proposal.clone().unwrap();
        let body: PacketBody = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let Captured::StageRun(h, commands) = body.call;
        assert_eq!(&h, prior);
        commands
    }

    pub fn snapshots<const N: usize>(&self, ids: [usize; N]) -> [Snapshot; N] {
        ids.map(|i| {
            self.link.0.members[i]
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .snapshot()
                .unwrap()
        })
    }

    fn delayed(&self) -> bool {
        let p = self.link.0.meter.lock().unwrap().proposal.clone().unwrap();
        self.link.send(2, &p).unwrap().fenced()
    }

    pub fn interrupt(
        &mut self,
        boundary: Boundary,
        mode: Mode,
        requests: &[Transaction],
    ) -> (Traffic, Recovery) {
        let before = self.snapshots([0, 1, 2]);
        self.take_traffic();
        self.link.0.meter.lock().unwrap().armed = Some(boundary);
        assert_eq!(self.leader.certify(mode, requests), Err(Failure::Unknown));
        let lost = self.take_traffic();
        assert_eq!((lost.staged, lost.discarded), (3, 3));
        assert_eq!(
            self.leader.read(0, Read::View(0, None)),
            Err(Failure::Unknown)
        );
        let stopped = self.snapshots([0, 1, 2]);
        let delayed = self.link.0.meter.lock().unwrap().proposal.clone();
        {
            let mut m = self.link.0.meter.lock().unwrap();
            m.armed = None;
            m.cut = None;
        }
        for slot in &self.link.0.members {
            drop(slot.lock().unwrap().take().unwrap())
        }
        let root = self.dir.path().join("nodes");
        fs::remove_dir_all(root.join("0")).unwrap();
        let start = Instant::now();
        for id in [1, 2] {
            let r = Replica::open(&root.join(id.to_string()), self.config, id as u8).unwrap();
            *self.link.0.members[id].lock().unwrap() = Some(r);
        }
        let reopened = self.snapshots([1, 2]);
        self.leader = Leader::elect(self.config, 2, self.link.clone()).unwrap();
        let elapsed_us = us(start);
        let elected = self.snapshots([1, 2]);
        let recovered = self.leader.head().clone();
        self.link.0.meter.lock().unwrap().proposal = delayed;
        let fenced = self.delayed();
        assert!(fenced);
        assert_eq!(recovered.slot, before[0].head.slot + requests.len() as u64);
        assert!(
            elected
                .iter()
                .all(|s| s.head == recovered && s.pending.is_none())
        );
        (
            lost,
            Recovery {
                boundary,
                before,
                stopped,
                reopened,
                elected,
                recovered,
                fenced,
                elapsed_us,
            },
        )
    }

    pub fn replace(&mut self) -> Switch {
        let root = self.dir.path().join("nodes");
        let mut t = Learner::open(&root.join("learner"), self.config).unwrap();
        let cap = Capacity {
            available_bytes: 4 * 1048576,
            incoming_bytes: 1048576,
            installs: 4,
            arrivals: 1,
        };
        let mut transfer = 0;
        let mut runs = vec![];
        let (config, new, learner, start) = {
            let mut a = self.link.0.members[1].lock().unwrap();
            let mut b = self.link.0.members[2].lock().unwrap();
            let (a, b) = (a.as_mut().unwrap(), b.as_mut().unwrap());
            while let Some(w) = Window::prefix([a, b], t.base().unwrap(), 0, cap, u64::MAX).unwrap()
            {
                let first = t.base().unwrap().head.slot + 1;
                t.begin(&w).unwrap();
                transfer += size(&w);
                let pieces: Vec<_> = (first..=w.through().slot)
                    .map(|s| a.export(&w, s, false).unwrap())
                    .collect();
                transfer += pieces.iter().map(size).sum::<u64>();
                runs.push(t.install_run(&pieces).unwrap());
            }
            let learner = t.snapshot().unwrap();
            assert_eq!(learner.head, *self.leader.head());
            let start = Instant::now();
            let (config, new) = live::promote([a, b], t).unwrap();
            (config, new, learner, start)
        };
        let replay_probes = new.validation_probes();
        *self.link.0.members[0].lock().unwrap() = Some(new);
        drop(self.link.0.members[1].lock().unwrap().take().unwrap());
        self.leader = Leader::elect(config, 1, self.link.clone()).unwrap();
        let elapsed_us = us(start);
        let pair = self.snapshots([0, 2]);
        let fenced = self.delayed();
        assert!(fenced);
        assert!(
            pair.iter()
                .all(|s| s.head == learner.head && s.pending.is_none())
        );
        Switch {
            config,
            replay_probes,
            runs,
            transfer,
            learner,
            pair,
            fenced,
            elapsed_us,
        }
    }
}
