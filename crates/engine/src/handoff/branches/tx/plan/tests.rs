//! Decision, witness and sharing tests for ordered cohort validation.

use std::sync::{Arc, Mutex};

use super::*;
use crate::handoff::Node;
use crate::handoff::owner::{Call, Owner, Response};

#[derive(Clone)]
struct Cluster([Arc<Mutex<Owner>>; 2]);

impl Transport for Cluster {
    fn exchange(&self, node: Node, request: Call) -> Response {
        self.0[usize::from(node == Node::B)]
            .lock()
            .unwrap()
            .handle(request)
    }
}

type Db = BranchStore<Cluster>;

fn open() -> (tempfile::TempDir, Db) {
    store_with(|path, owners| BranchStore::create(path, Plan::Delta, owners))
}

fn store_with(create: impl FnOnce(&Path, Cluster) -> Result<Db>) -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let owners = Cluster(
        ["a", "b"].map(|name| Arc::new(Mutex::new(Owner::create(&dir.path().join(name)).unwrap()))),
    );
    let path = dir.path().join("catalog");
    (dir, create(&path, owners).unwrap())
}

fn put_doc(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}

fn tombstone(key: u8, time: i64) -> Write {
    Write {
        key,
        time,
        edit: Edit::Delete("gone".into()),
    }
}

fn seed(db: &mut Db, id: u64, writes: Vec<Write>) -> View {
    let base = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id,
            base,
            action: Action::Update(writes),
        },
    )
    .unwrap();
    db.view(0, 0, None).unwrap()
}

fn policy(db: &mut Db, id: u64, rule: Rule, base: &View) {
    db.commit(
        0,
        &Request {
            id,
            base: base.clone(),
            action: Action::Policy(rule),
        },
    )
    .unwrap();
}

fn seen(db: &mut Db, view: &View, key: u8, select: Select) -> Option<(VersionId, i64)> {
    db.point(0, view, key, select)
        .unwrap()
        .document
        .map(|doc| (doc.id, doc.time))
}

fn witness(key: u8, select: Select, seen: Option<(VersionId, i64)>) -> Witness {
    Witness { key, select, seen }
}

fn dummy() -> View {
    View {
        branch: 0,
        cut: Pin {
            domain: crate::StoreId([0; 16]),
            epoch: 1,
            group: 7,
            through: 7,
            checkpoint: 0,
            commitment: String::new(),
        },
        policy: 0,
    }
}

fn attempt(
    id: u64,
    base: &View,
    reads: Vec<Witness>,
    writes: Vec<Write>,
    unique: Vec<u8>,
) -> Input {
    Input {
        actor: 0,
        id,
        base: base.clone(),
        reads,
        writes,
        unique,
        spans: vec![],
    }
}

fn verdicts(batch: &Batch) -> Vec<Verdict> {
    batch.outcomes.iter().map(|one| one.verdict).collect()
}

const MODES: [Mode; 3] = [Mode::Serial, Mode::Ordered, Mode::Parallel];

mod pure;
mod reuse;
mod store;
