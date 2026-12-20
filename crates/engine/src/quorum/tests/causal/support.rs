use super::*;
use crate::quorum::indexed;
use branches::{
    Action, Cursor, Document, Edit, Hit, Page, Query, Request, Rule, Select, View, Write,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(super) const TEXTS: [[&str; 8]; 3] = [
    [
        "alpha alpha",
        "alpha beta",
        "alpha gamma gamma",
        "beta gamma",
        "alpha delta",
        "delta",
        "gamma alpha alpha alpha",
        "epsilon",
    ],
    [
        "alpha beta gamma",
        "beta beta",
        "alpha",
        "gamma gamma gamma",
        "delta alpha",
        "epsilon beta",
        "alpha epsilon epsilon",
        "gamma",
    ],
    [
        "alpha alpha alpha beta",
        "gamma",
        "beta beta",
        "alpha epsilon",
        "beta alpha",
        "alpha",
        "gamma gamma",
        "zeta",
    ],
];

pub(super) struct Domain {
    _dir: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) cfg: Config,
}

impl Domain {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("domain");
        let cfg = bootstrap(&root, Design::Complete, [0, 1, 2]).unwrap();
        Self {
            _dir: dir,
            root,
            cfg,
        }
    }

    pub(super) fn open(&self, id: u8) -> Replica {
        let mut r = Replica::open(&self.root.join(id.to_string()), self.cfg, id).unwrap();
        r.use_closure(Closure::Carry).unwrap();
        r
    }

    pub(super) fn net(&self, mask: u8, accept: u8, learn: u8, mode: Option<Serving>) -> TestNet {
        let peers = std::array::from_fn(|i| {
            let id = i as u8;
            let mut r = self.open(id);
            if let Some(mode) = mode
                && id < 2
            {
                r.enable_online_index(mode).unwrap();
            }
            Mutex::new(r)
        });
        TestNet {
            peers: Arc::new(peers),
            mask,
            accept,
            learn,
        }
    }

    pub(super) fn reopen(&self, mask: u8, accept: u8, learn: u8) -> TestNet {
        self.net(mask, accept, learn, None)
    }
}

pub(super) fn net_from(peers: [Replica; 3], mask: u8, accept: u8, learn: u8) -> TestNet {
    TestNet {
        peers: Arc::new(peers.map(Mutex::new)),
        mask,
        accept,
        learn,
    }
}

pub(super) fn flush(net: &TestNet) {
    for peer in net.peers.iter() {
        peer.lock().unwrap().flush_projection().unwrap();
    }
}

pub(super) fn native_queries(net: &TestNet, member: usize) -> Option<u64> {
    net.peers[member].lock().unwrap().native_queries()
}

pub(super) fn counts(net: &TestNet) -> [u64; 2] {
    std::array::from_fn(|i| native_queries(net, i).expect("native voter"))
}

pub(super) fn total(c: [u64; 2]) -> u64 {
    c[0] + c[1]
}

pub(super) fn view_of<N: Network>(l: &Leader<N>) -> View {
    let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
        panic!("expected view")
    };
    v
}

pub(super) fn at_cut<N: Network>(l: &Leader<N>, actor: u32, branch: u32, through: u64) -> View {
    let Answer::View(v) = l.read(actor, Read::At(branch, through)).unwrap() else {
        panic!("expected cut {through}")
    };
    assert_eq!(v.cut.through, through);
    v
}

pub(super) fn query(text: &str, start: u8, end: u8) -> Query {
    Query {
        select: Select::Latest,
        start,
        end,
        text: Some(text.into()),
    }
}

pub(super) fn window<N: Network>(
    l: &Leader<N>,
    ids: [u64; 8],
    base: u8,
    tag: usize,
) -> Vec<Transaction> {
    let mut txs = l.begin_group(0, 0, &ids).unwrap();
    for (i, tx) in txs.iter_mut().enumerate() {
        tx.put(
            base + i as u8,
            100 * (tag as i64 + 1) + i as i64,
            TEXTS[tag][i],
        )
        .unwrap();
    }
    txs
}

pub(super) fn publish<N: Network>(l: &mut Leader<N>, txs: &[Transaction]) -> Batch {
    let cut = l.prepare_cut(CutMode::InlineSeal, txs).unwrap();
    l.publish_cut(cut).unwrap()
}

pub(super) fn publish_checked<N: Network>(
    l: &mut Leader<N>,
    txs: &[Transaction],
    first: u64,
) -> Batch {
    let batch = publish(l, txs);
    assert_eq!(
        batch
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (first..first + 8).collect::<Vec<_>>()
    );
    assert!(
        batch
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    batch
}

pub(super) fn read_page<N: Network>(
    l: &Leader<N>,
    actor: u32,
    view: View,
    q: Query,
    cursor: Option<Cursor>,
    limit: usize,
) -> Result<Page<Hit>> {
    let Answer::Hits(page) = l.read(actor, Read::Page(view, q, cursor, limit))? else {
        panic!("expected hits")
    };
    Ok(page)
}

pub(super) fn rank_routed(
    l: &Leader<TestNet>,
    net: &TestNet,
    actor: u32,
    view: View,
    q: Query,
    limit: usize,
) -> Page<Hit> {
    let before = counts(net);
    let page = read_page(l, actor, view, q.clone(), None, limit).unwrap();
    let after = counts(net);
    assert_eq!(
        total(after),
        total(before) + 1,
        "expected one native rank route"
    );
    assert_eq!(page.query.as_ref(), Some(&q));
    page
}

pub(super) fn point<N: Network>(
    l: &Leader<N>,
    actor: u32,
    view: View,
    key: u8,
    select: Select,
) -> Result<Option<Document>> {
    let Answer::Point(p) = l.read(actor, Read::Point(view, key, select))? else {
        panic!("expected point")
    };
    Ok(p.document)
}

pub(super) fn write_command(base: View, id: u64) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Update(vec![Write {
                key: 1,
                time: 5,
                edit: Edit::Put(id.to_string()),
            }]),
        },
    }
}

pub(super) fn policy_command(base: View, id: u64, rule: Rule) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base,
            action: Action::Policy(rule),
        },
    }
}

pub(super) fn audit(net: &TestNet, member: usize) -> Result<Vec<indexed::Construction>> {
    net.peers[member].lock().unwrap().audit_construction()
}

pub(super) fn audit_ok(net: &TestNet, member: usize) -> Vec<indexed::Construction> {
    audit(net, member).unwrap()
}

pub(super) fn terminal(net: &TestNet, member: usize) -> Result<Vec<u8>> {
    net.peers[member].lock().unwrap().audit_terminal()
}
