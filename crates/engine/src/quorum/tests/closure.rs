use super::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

mod adoption;
mod budget;
mod competing;
mod packets;
mod reelect;

const MODES: [Closure; 4] = [
    Closure::Recorded,
    Closure::Overlap,
    Closure::Frontier,
    Closure::Carry,
];

/// One fresh domain per scenario, reopened only through its real stores.
struct Cluster {
    _dir: tempfile::TempDir,
    root: PathBuf,
    cfg: Config,
}

impl Cluster {
    fn new(mode: Closure) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("domain");
        let layout = if mode == Closure::Frontier {
            live::Layout::Protected
        } else {
            live::Layout::Inline
        };
        let cfg = live::bootstrap_with(&root, [1, 2, 3], layout).unwrap();
        Self {
            _dir: dir,
            root,
            cfg,
        }
    }

    fn replica(&self, member: u8, mode: Closure) -> Replica {
        let mut r = Replica::open(&self.root.join(member.to_string()), self.cfg, member).unwrap();
        r.use_closure(mode).unwrap();
        r
    }

    fn net(&self, mode: Closure, mask: u8, accept: u8, learn: u8) -> TestNet {
        TestNet {
            peers: Arc::new(std::array::from_fn(|i| {
                Mutex::new(self.replica(i as u8, mode))
            })),
            mask,
            accept,
            learn,
        }
    }

    fn all(&self, mode: Closure) -> TestNet {
        self.net(mode, 7, 7, 7)
    }
}

fn ask(net: &TestNet, member: u8, packet: Packet) -> Result<Value> {
    net.send(member, &packet).unwrap().value
}

fn single(l: &Leader<TestNet>, id: u64) -> Command {
    write(view(l), id)
}

/// Four checked positions in one ordered proposal.
fn group(l: &Leader<impl Network>, tag: u64) -> Vec<Transaction> {
    (0..4)
        .map(|i| {
            let mut t = l.begin(0, 0, tag * 10 + i).unwrap();
            t.put(9, 5, &format!("wide {tag} {i}")).unwrap();
            t
        })
        .collect()
}

fn latest(l: &Leader<TestNet>, at: u64, key: u8) -> Option<String> {
    let Answer::View(v) = l.read(0, Read::At(0, at)).unwrap() else {
        panic!("missing cut {at}")
    };
    let Answer::Point(p) = l.read(0, Read::Point(v, key, Select::Latest)).unwrap() else {
        panic!("missing point {key}")
    };
    match p.document.map(|d| d.edit) {
        None => None,
        Some(Edit::Put(text)) => Some(text),
        Some(_) => panic!("unexpected edit at {key}"),
    }
}

fn lagging(mode: Closure) -> bool {
    matches!(mode, Closure::Frontier | Closure::Carry)
}

/// The durable head plus the unsealed learned positions must span the live head.
fn held(r: &Replica, mode: Closure) -> (u64, u64) {
    let head = r.snapshot().unwrap().head.slot;
    let c = r.closure().unwrap();
    assert!(c.policy == mode, "the closure policy is sticky");
    assert_eq!(
        c.durable.slot + c.debt,
        head,
        "durable plus debt spans head"
    );
    (c.durable.slot, c.debt)
}

fn expect(r: &Replica, mode: Closure, head: u64, durable: u64, debt: u64) {
    assert_eq!(r.snapshot().unwrap().head.slot, head, "live learned head");
    assert_eq!(held(r, mode), (durable, debt), "durable and unsealed");
    if lagging(mode) {
        assert!(debt <= 4, "at most one held run");
    } else {
        assert_eq!(debt, 0, "sealed on learn");
    }
}

fn pending(r: &Replica) -> Option<u64> {
    r.snapshot().unwrap().pending.map(|p| p.slot)
}
