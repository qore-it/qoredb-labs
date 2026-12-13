use super::transport::{Worker, rpc, rpc_with_read_timeout, serve, socket};
use super::{bootstrap, us};
use qoredb::handoff::branches::{Action, Edit, Error, Request, Rule, Select, View, Write};
use qoredb::quorum::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DISK_REPLY: Duration = Duration::from_secs(30);

const ROLES: [&str; 3] = ["one", "two", "three"];

#[derive(Serialize, Deserialize)]
enum Question {
    Peer(Box<Packet>),
    Inspect,
    Drain,
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Peer(Box<Response>),
    Snapshot(Box<Report>),
}

#[derive(Serialize, Deserialize)]
pub struct Report {
    snap: Snapshot,
    closure: ClosureState,
    projection: Projection,
}

pub fn child(root: &Path, role: &str) {
    let (cfg, policy): (Config, Closure) =
        serde_json::from_slice(&fs::read(root.join("profile")).unwrap()).unwrap();
    let id = ROLES.iter().position(|s| *s == role).unwrap();
    let mut r = Replica::open(&root.join(id.to_string()), cfg, id as u8).unwrap();
    r.use_closure(policy).unwrap();
    serve(&socket(root, role), |command: Question| match command {
        Question::Peer(p) => Reply::Peer(Box::new(r.handle(*p))),
        Question::Inspect | Question::Drain => {
            if matches!(command, Question::Drain) {
                r.flush_projection().unwrap();
            }
            Reply::Snapshot(Box::new(Report {
                snap: r.snapshot().unwrap(),
                closure: r.closure().unwrap(),
                projection: r.projection().unwrap(),
            }))
        }
    })
}

#[derive(Default)]
struct Fault {
    discard: bool,
    lost: u64,
    captured: Option<Packet>,
}

#[derive(Clone)]
struct Link {
    root: PathBuf,
    available: u8,
    fault: Arc<Mutex<Fault>>,
}

impl Link {
    fn get(&self, id: usize) -> Report {
        let Reply::Snapshot(snapshot) =
            rpc(&socket(&self.root, ROLES[id]), &Question::Inspect).unwrap()
        else {
            panic!("snapshot")
        };
        *snapshot
    }
}

impl Network for Link {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        if self.available & (1 << id) == 0 {
            return None;
        }
        let request = Question::Peer(Box::new(p.clone()));
        let Reply::Peer(response) = rpc_with_read_timeout(
            &socket(&self.root, ROLES[id as usize]),
            &request,
            DISK_REPLY,
        )
        .unwrap() else {
            panic!("packet")
        };
        let mut f = self.fault.lock().unwrap();
        if id == 2 && p.is_accept() {
            f.captured = Some(p.clone())
        }
        if f.discard && p.is_learning() {
            f.lost += 1;
            return None;
        }
        Some(*response)
    }
}

type Writer = Leader<Link>;

fn view(l: &Writer, branch: u32, slot: u64) -> View {
    let Answer::View(v) = l.read(branch, Read::At(branch, slot)).unwrap() else {
        panic!("view")
    };
    v
}

fn edit(l: &Writer, v: &View, key: u8) -> Edit {
    let Answer::Point(p) = l
        .read(v.branch, Read::Point(v.clone(), key, Select::Latest))
        .unwrap()
    else {
        panic!("point")
    };
    p.document.unwrap().edit
}

fn ordinary(l: &mut Writer, id: u64, base: View, action: Action) {
    let command = Command {
        actor: 0,
        request: Request { id, base, action },
    };
    assert_eq!(l.commit(&command).unwrap().sequence, id);
}

fn group(l: &Writer, id: u64, key: u8) -> Vec<Transaction> {
    let mut a = l.begin(0, 0, id).unwrap();
    a.put(key, 30, "red").unwrap();
    a.put(key + 128, 30, "joint").unwrap();
    let mut b = l.begin(0, 0, id + 1).unwrap();
    l.point(&mut b, key, Select::Latest).unwrap();
    b.put(key + 1, 40, "rejected").unwrap();
    let mut c = l.begin(0, 0, id + 2).unwrap();
    c.put(key, 30, "blue").unwrap();
    let mut d = l.begin(0, 0, id + 3).unwrap();
    l.point(&mut d, 5, Select::Latest).unwrap();
    vec![a, b, c, d]
}

fn check(batch: &Batch, base: u64, reused: bool) {
    assert_eq!(batch.reused, [reused; 4]);
    let verdicts = [
        Verdict::Committed,
        Verdict::Conflict,
        Verdict::Committed,
        Verdict::ReadOnly,
    ];
    assert_eq!(batch.outcomes.len(), 4);
    for (i, o) in batch.outcomes.iter().enumerate() {
        assert_eq!(o.verdict, verdicts[i]);
        assert_eq!(o.receipt.events, [2, 0, 1, 0][i]);
        assert_eq!(o.receipt.sequence, base + i as u64 + 1);
    }
}

#[derive(Serialize)]
pub struct Crash {
    config: Config,
    first: Batch,
    second: Option<Batch>,
    observed: [Report; 3],
    stopped: [Report; 3],
    reopened: [Report; 2],
    elected: [Report; 2],
    lost: u64,
    pressure: Failure,
    isolated: Failure,
    fenced: bool,
    retried: [Batch; 2],
    mismatch: Failure,
    fork: View,
    pub elapsed_us: u64,
}

pub fn exercise(policy: Closure, lose: bool) -> Crash {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("nodes");
    let config = bootstrap(&root, policy);
    fs::write(
        root.join("profile"),
        serde_json::to_vec(&(config, policy)).unwrap(),
    )
    .unwrap();
    let mut workers = ROLES.map(|name| Worker::start(&root, name));
    let mut wire = Link {
        root: root.clone(),
        available: 7,
        fault: Arc::default(),
    };
    let mut l = Leader::elect(config, 1, wire.clone()).unwrap();
    let seed = view(&l, 0, 0);
    ordinary(
        &mut l,
        1,
        seed,
        Action::Update(vec![Write {
            key: 7,
            time: 1,
            edit: Edit::Put("private".into()),
        }]),
    );
    let old = view(&l, 0, 1);
    ordinary(&mut l, 2, old.clone(), Action::Policy(Rule::Erase(7)));
    for role in ROLES {
        let Reply::Snapshot(r) =
            rpc_with_read_timeout(&socket(&root, role), &Question::Drain, DISK_REPLY).unwrap()
        else {
            panic!("drain")
        };
        assert_eq!((r.closure.debt, r.projection.debt), (0, 0));
    }
    let a = group(&l, 101, 1);
    let first = l.certify(Mode::Ordered, &a).unwrap();
    check(&first, 2, false);
    let observed = [0, 1, 2].map(|i| wire.get(i));
    let b = group(&l, 201, 3);
    wire.fault.lock().unwrap().discard = lose;
    let close = l.certify(Mode::Ordered, &b);
    let (lost, delayed) = {
        let mut f = wire.fault.lock().unwrap();
        f.discard = false;
        (f.lost, f.captured.clone().unwrap())
    };
    let second = if lose {
        assert_eq!(close, Err(Failure::Unknown));
        assert_eq!(l.read(0, Read::View(0, None)), Err(Failure::Unknown));
        None
    } else {
        let batch = close.unwrap();
        check(&batch, 6, false);
        Some(batch)
    };
    assert_eq!(lost, if lose { 3 } else { 0 });
    let pressure = if lose {
        l.certify(Mode::Ordered, &a).unwrap_err()
    } else {
        let extra = l.begin(0, 0, 333).unwrap();
        l.certify(Mode::Ordered, &[extra]).unwrap_err()
    };
    assert_eq!(
        pressure,
        if lose {
            Failure::Unknown
        } else {
            Failure::Limit
        }
    );
    let stopped = [0, 1, 2].map(|i| wire.get(i));
    assert!(
        stopped
            .iter()
            .all(|s| s.snap.head.slot == 10 && s.snap.pending.is_none())
    );
    drop(l);
    for w in &mut workers {
        w.kill()
    }
    fs::remove_dir_all(root.join("0")).unwrap();
    let start = Instant::now();
    let _survivors = [1, 2].map(|i| Worker::start(&root, ROLES[i]));
    wire.available = 6;
    let reopened = [1, 2].map(|i| wire.get(i));
    let isolated = Leader::elect(
        config,
        2,
        Link {
            available: 2,
            ..wire.clone()
        },
    )
    .err()
    .unwrap();
    assert_eq!(isolated, Failure::NoQuorum);
    let mut next = Leader::elect(config, 3, wire.clone()).unwrap();
    let elapsed_us = us(start);
    let elected = [1, 2].map(|i| wire.get(i));
    assert_eq!(next.head(), &stopped[0].snap.head);
    let fenced = wire.send(2, &delayed).unwrap().fenced();
    assert!(fenced);
    let retried = [
        next.certify(Mode::Ordered, &a).unwrap(),
        next.certify(Mode::Ordered, &b).unwrap(),
    ];
    check(&retried[0], 2, true);
    check(&retried[1], 6, true);
    assert_eq!(retried[0].outcomes, first.outcomes);
    if let Some(result) = &second {
        assert_eq!(result.outcomes, retried[1].outcomes)
    }
    let mut wrong = b[1].clone();
    wrong.put(40, 1, "altered").unwrap();
    let mismatch = next.certify(Mode::Ordered, &[wrong]).unwrap_err();
    assert_eq!(mismatch, Failure::Rejected(Error::Mismatch));
    assert_eq!(
        next.read(0, Read::Point(old, 7, Select::Latest)),
        Err(Failure::Rejected(Error::Stale))
    );
    assert_eq!(edit(&next, &view(&next, 0, 1), 7), Edit::Erased);
    for (key, at) in [(1, 3), (3, 7)] {
        assert_eq!(
            edit(&next, &view(&next, 0, at), key),
            Edit::Put("red".into())
        );
        assert_eq!(
            edit(&next, &view(&next, 0, at + 1), key + 128),
            Edit::Put("joint".into())
        );
        assert_eq!(
            edit(&next, &view(&next, 0, at + 2), key),
            Edit::Put("blue".into())
        );
    }
    let selected = view(&next, 0, 3);
    ordinary(&mut next, 11, selected, Action::Fork { child: 1, owner: 1 });
    let fork = view(&next, 1, 11);
    assert_eq!(edit(&next, &fork, 1), Edit::Put("red".into()));
    Crash {
        config,
        first,
        second,
        observed,
        stopped,
        reopened,
        elected,
        lost,
        pressure,
        isolated,
        fenced,
        retried,
        mismatch,
        fork,
        elapsed_us,
    }
}
