//! Two independent stores behind one replicated branch catalog.

use std::sync::{Arc, Mutex};

use super::*;
use crate::handoff::{
    Node,
    owner::{Call, Owner, Response},
};

#[derive(Clone)]
pub(super) struct Cluster([Arc<Mutex<Owner>>; 2]);

impl Transport for Cluster {
    fn exchange(&self, node: Node, request: Call) -> Response {
        self.0[usize::from(node == Node::B)]
            .lock()
            .unwrap()
            .handle(request)
    }
}

pub(super) type Db = BranchStore<Cluster>;

pub(super) fn replica() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let owners = Cluster(
        ["a", "b"].map(|name| Arc::new(Mutex::new(Owner::create(&dir.path().join(name)).unwrap()))),
    );
    let db = Db::new_replica(&dir.path().join("catalog"), owners).unwrap();
    (dir, db)
}

pub(super) fn write(key: u8, text: &str) -> Write {
    Write {
        key,
        time: 1,
        edit: Edit::Put(text.into()),
    }
}

pub(super) fn input(db: &mut Db, actor: u32, id: u64, writes: Vec<Write>) -> Input {
    let base = db.view(actor, 0, None).unwrap();
    Input {
        actor,
        id,
        base,
        reads: vec![],
        spans: vec![],
        writes,
        unique: vec![],
    }
}

/// The verdict an ordered plan reaches for one request on its own.
pub(super) fn planned(db: &mut Db, request: &Input) -> Verdict {
    db.plan(Mode::Ordered, std::slice::from_ref(request))
        .unwrap()
        .outcomes[0]
        .verdict
}

pub(super) fn apply(db: &mut Db, request: &Input, verdict: Verdict, tag: &str) -> Result<Receipt> {
    db.apply_replicated(request.actor, &request.request(verdict), tag)
}
