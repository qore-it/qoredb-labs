use super::{Client, bytes};
use qoredb::Receipt;
use qoredb::quorum::live::{self, Base, Capacity, Learner, MAX_PIECE, Piece, Window};
use qoredb::quorum::*;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

const CAPACITY: Capacity = Capacity {
    available_bytes: MAX_PIECE as u64 * 2,
    incoming_bytes: MAX_PIECE as u64,
    installs: 2,
    arrivals: 1,
};

#[derive(Default)]
struct Traffic {
    lose: bool,
    dropping: bool,
    drops: u64,
    accepts: [Option<Packet>; 3],
    bytes: u64,
}

struct Nodes {
    members: [Mutex<Option<Replica>>; 3],
    traffic: Mutex<Traffic>,
}

#[derive(Clone)]
struct Wire(Arc<Nodes>);

impl Network for Wire {
    fn send(&self, member: u8, p: &Packet) -> Option<Response> {
        let mut peer = self.0.members[member as usize].lock().unwrap();
        let response = peer.as_mut()?.handle(p.clone());
        let mut traffic = self.0.traffic.lock().unwrap();
        if p.is_accept() {
            traffic.accepts[member as usize] = Some(p.clone());
        }
        traffic.bytes += bytes(p) + bytes(&response);
        if traffic.dropping {
            traffic.drops += 1;
            return None;
        }
        Some(response)
    }

    fn boundary(&self, phase: Boundary) {
        let mut traffic = self.0.traffic.lock().unwrap();
        traffic.dropping = traffic.lose && phase == Boundary::Accepted;
    }
}

#[derive(Serialize)]
pub struct Recovery {
    chosen: Head,
    lost_responses: u64,
    old_term_fenced: bool,
    survivors: [Snapshot; 2],
}

#[derive(Serialize)]
pub struct Switch {
    pub config: Config,
    pub pair: [Snapshot; 2],
    fenced: [bool; 2],
}

pub struct Cluster {
    pub config: Config,
    pub recovery: Option<Recovery>,
    pub preimages: Vec<String>,
    pub ack: Option<Instant>,
    link: Wire,
    leader: Leader<Wire>,
}

impl Client for Cluster {
    fn read(&mut self, actor: u32, read: Read) -> Result<Answer, Failure> {
        self.leader.read(actor, read)
    }

    fn commit(&mut self, cmd: &Command) -> Result<Receipt, Failure> {
        let prior = self.leader.head().clone();
        let receipt = self.leader.commit(cmd)?;
        self.ack = Some(Instant::now());
        if receipt.sequence > prior.slot {
            self.preimages
                .push(serde_json::to_string(&(prior, cmd)).unwrap());
        }
        Ok(receipt)
    }

    fn lose_ack(&mut self, cmd: &Command) {
        let prior = self.leader.head().clone();
        self.traffic().lose = true;
        assert_eq!(self.commit(cmd), Err(Failure::Unknown));
        let drops = {
            let mut t = self.traffic();
            t.lose = false;
            t.dropping = false;
            t.drops
        };
        assert_eq!(drops, 2);
        let survivors = self.pair([1, 2]);
        assert_eq!(survivors[0].head.slot, prior.slot + 1);
        self.preimages
            .push(serde_json::to_string(&(prior, cmd)).unwrap());
        assert!(survivors.iter().all(|s| s.pending.is_none()));
        self.leader = Leader::elect(self.config, 2, self.link.clone()).unwrap();
        assert_eq!(*self.leader.head(), survivors[0].head);
        let old_term_fenced = self.delayed(1);
        assert!(old_term_fenced);
        self.recovery = Some(Recovery {
            chosen: self.leader.head().clone(),
            survivors,
            old_term_fenced,
            lost_responses: drops,
        });
    }
}

impl Cluster {
    pub fn new(root: &Path) -> Self {
        let config = live::bootstrap(root, [10, 20, 30]).unwrap();
        let link = Wire(Arc::new(Nodes {
            members: std::array::from_fn(|i| {
                let root = root.join(i.to_string());
                Mutex::new(Some(Replica::open(&root, config, i as u8).unwrap()))
            }),
            traffic: Mutex::default(),
        }));
        let leader = Leader::elect(config, 1, link.clone()).unwrap();
        Self {
            config,
            link,
            leader,
            recovery: None,
            preimages: Vec::new(),
            ack: None,
        }
    }

    fn traffic(&self) -> MutexGuard<'_, Traffic> {
        self.link.0.traffic.lock().unwrap()
    }

    pub fn peer_bytes(&self) -> u64 {
        self.traffic().bytes
    }

    fn member(&self, i: usize) -> MutexGuard<'_, Option<Replica>> {
        self.link.0.members[i].lock().unwrap()
    }

    pub fn pair(&self, ids: [usize; 2]) -> [Snapshot; 2] {
        let pair = ids.map(|i| self.member(i).as_ref().unwrap().snapshot().unwrap());
        assert_eq!(pair[0].head, pair[1].head);
        pair
    }

    pub fn pin(&self, base: Base) -> Window {
        let (a, b) = (self.member(1), self.member(2));
        Window::pin(
            [a.as_ref().unwrap(), b.as_ref().unwrap()],
            base,
            0,
            CAPACITY,
        )
        .unwrap()
    }

    pub fn congested(&self, base: Base) -> Failure {
        let (a, b) = (self.member(1), self.member(2));
        let cap = Capacity {
            incoming_bytes: CAPACITY.available_bytes,
            ..CAPACITY
        };
        Window::pin([a.as_ref().unwrap(), b.as_ref().unwrap()], base, 0, cap).unwrap_err()
    }

    pub fn piece(&self, cut: &Window, slot: u64, image: bool) -> Piece {
        self.member(1)
            .as_mut()
            .unwrap()
            .export(cut, slot, image)
            .unwrap()
    }

    pub fn remove(&self, root: &Path) {
        drop(self.member(0).take().unwrap());
        fs::remove_dir_all(root.join("0")).unwrap();
        assert!(!root.join("0").exists());
    }

    pub fn minority(&self) -> Failure {
        let other = self.member(1).take().unwrap();
        let refusal = self.leader.read(0, Read::View(0, None)).unwrap_err();
        *self.member(1) = Some(other);
        refusal
    }

    fn delayed(&self, id: usize) -> bool {
        let p = self.traffic().accepts[id].clone().unwrap();
        self.member(id).as_mut().unwrap().handle(p).fenced()
    }

    pub fn switch(&mut self, target: Learner) -> Switch {
        let (config, replacement) = {
            let (mut a, mut b) = (self.member(1), self.member(2));
            live::promote([a.as_mut().unwrap(), b.as_mut().unwrap()], target).unwrap()
        };
        *self.member(0) = Some(replacement);
        drop(self.member(1).take().unwrap());
        self.config = config;
        self.leader = Leader::elect(config, 1, self.link.clone()).unwrap();
        let fenced = [self.delayed(0), self.delayed(2)];
        assert_eq!(fenced, [true; 2]);
        let pair = self.pair([0, 2]);
        assert_eq!(pair[0].head, *self.leader.head());
        Switch {
            config,
            pair,
            fenced,
        }
    }
}
