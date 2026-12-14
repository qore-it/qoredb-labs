//! A real in-process live Complete quorum: bootstrap, commits and promotion.

use std::path::Path;
use std::sync::{Arc, Mutex};

use qoredb::handoff::branches::{Action, Edit, Request, View, Write};
use qoredb::quorum::live::{self, Capacity, Learner, MAX_PIECE, Window};
use qoredb::quorum::{
    Answer, Command, Config, Head, Leader, Network, Packet, Read, Replica, Response,
};

pub const PLACEMENT: [u8; 3] = [10, 20, 30];

const CAPACITY: Capacity = Capacity {
    available_bytes: 2 * MAX_PIECE as u64,
    incoming_bytes: MAX_PIECE as u64,
    installs: 2,
    arrivals: 1,
};

/// In-process trusted transport over the three voting members.
#[derive(Clone)]
pub struct Net {
    peers: Arc<[Mutex<Replica>; 3]>,
    accept: u8,
    learn: u8,
}

impl Net {
    pub fn open(root: &Path, config: Config, names: [&str; 3]) -> Self {
        let replicas: [Replica; 3] = std::array::from_fn(|i| {
            Replica::open(&root.join(names[i]), config, i as u8)
                .map_err(|error| format!("member {i}: {error:?}"))
                .unwrap()
        });
        Self::from_replicas(replicas)
    }

    pub fn from_replicas(replicas: [Replica; 3]) -> Self {
        Self {
            peers: Arc::new(replicas.map(Mutex::new)),
            accept: 7,
            learn: 7,
        }
    }

    pub fn with_learn(mut self, learn: u8) -> Self {
        self.learn = learn;
        self
    }

    pub fn members(self) -> [Replica; 3] {
        Arc::try_unwrap(self.peers)
            .ok()
            .expect("network still shared")
            .map(|member| member.into_inner().unwrap())
    }
}

impl Network for Net {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        let mask = if packet.is_accept() {
            self.accept
        } else if packet.is_learning() {
            self.learn
        } else {
            7
        };
        if mask & (1 << id) == 0 {
            return None;
        }
        Some(
            self.peers[id as usize]
                .lock()
                .unwrap()
                .handle(packet.clone()),
        )
    }
}

pub fn view<N: Network>(leader: &Leader<N>) -> View {
    let Answer::View(view) = leader.read(0, Read::View(0, None)).unwrap() else {
        panic!("missing view")
    };
    view
}

pub fn write(base: View, id: u64) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Update(vec![Write {
                key: 2,
                time: id as i64,
                edit: Edit::Put(format!("red blue {id}")),
            }]),
        },
    }
}

/// Boot the live quorum (three voters plus the fresh learner).
pub fn boot(root: &Path) -> Config {
    live::bootstrap(root, PLACEMENT).unwrap()
}

/// Commit `n` decisions with a fresh leader and return the resulting head.
pub fn commit(net: Net, config: Config, term: u64, first: u64, n: u64) -> Head {
    let mut leader = Leader::elect(config, term, net).unwrap();
    for step in 0..n {
        let base = view(&leader);
        leader.commit(&write(base, first + step)).unwrap();
    }
    leader.head().clone()
}

/// Catch the learner up to the donor head and promote it as member 0.
///
/// Every replica is dropped before returning so the root is closed again.
pub fn promote(root: &Path, config: Config) -> (Config, Head) {
    let mut donors = [
        Replica::open(&root.join("1"), config, 1).unwrap(),
        Replica::open(&root.join("2"), config, 2).unwrap(),
    ];
    let mut learner = Learner::open(&root.join("learner"), config).unwrap();
    let base = learner.base().unwrap();
    let from = base.head.slot + 1;
    let cut = Window::pin([&donors[0], &donors[1]], base, 0, CAPACITY).unwrap();
    learner.begin(&cut).unwrap();
    for slot in from..=cut.through().slot {
        let materialize = slot % 2 == 1;
        let piece = donors[slot as usize % 2]
            .export(&cut, slot, materialize)
            .unwrap();
        learner.install(&piece, materialize).unwrap();
    }
    let through = cut.through().clone();
    let (next, member) = live::promote(donors.each_mut(), learner).unwrap();
    assert_eq!(next.generation, 2);
    assert_eq!(member.snapshot().unwrap().term, 0);
    drop(member);
    drop(donors);
    (next, through)
}

/// A fresh term above every sealed member term.
pub fn next_term(seal: &crate::backup::Seal) -> u64 {
    seal.members
        .iter()
        .map(|member| member.term)
        .max()
        .unwrap_or(0)
        + 1
}
