use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::backup::{self, BackupOptions};
use crate::handoff::Node;
use crate::handoff::owner::{Call, Owner, Refusal, Response};
use crate::{CommitRequest, Operation};

use super::*;

/// Two real owners, with a switch for a body that cannot be read back.
#[derive(Clone)]
struct Pair {
    owners: [Arc<Mutex<Owner>>; 2],
    lost: Arc<Mutex<BTreeSet<String>>>,
}

impl Pair {
    fn create(root: &Path) -> Self {
        std::fs::create_dir_all(root).unwrap();
        Self {
            owners: ["a", "b"]
                .map(|name| Arc::new(Mutex::new(Owner::create(&root.join(name)).unwrap()))),
            lost: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }

    fn lose(&self, text: &str) {
        self.lost.lock().unwrap().insert(digest(text));
    }

    fn heal(&self) {
        self.lost.lock().unwrap().clear();
    }
}

impl Transport for Pair {
    fn exchange(&self, node: Node, call: Call) -> Response {
        if let Call::Get { key } = &call
            && self.lost.lock().unwrap().contains(key)
        {
            return Err(Refusal::Unavailable);
        }
        self.owners[usize::from(node == Node::B)]
            .lock()
            .unwrap()
            .handle(call)
    }
}

type Db = BranchStore<Pair>;

/// Independent replicas of one genesis domain, as bootstrap builds them.
struct Cluster {
    dir: PathBuf,
    genesis: PathBuf,
    domain: StoreId,
}

impl Cluster {
    fn new(dir: &Path) -> Self {
        let root = dir.join("template");
        let pair = Pair::create(&root.join("owners"));
        let view = root.join("view");
        let template = BranchStore::new_replica(&view, pair).unwrap();
        let domain = template.catalog_info().unwrap().store_id;
        drop(template);
        let genesis = dir.join("genesis");
        backup::backup(&view, &genesis, BackupOptions::default()).unwrap();
        Self {
            dir: dir.to_path_buf(),
            genesis,
            domain,
        }
    }

    fn replica(&self, name: &str) -> (Db, Pair, PathBuf) {
        let pair = Pair::create(&self.dir.join(name));
        let path = self.dir.join(format!("{name}-view"));
        let report = backup::restore(&self.genesis, &path, BackupOptions::default()).unwrap();
        assert_eq!(report.store.store_id, self.domain);
        let db = BranchStore::open_replica(&path, pair.clone()).unwrap();
        (db, pair, path)
    }
}

fn put(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}

fn delete(key: u8, time: i64) -> Write {
    Write {
        key,
        time,
        edit: Edit::Delete(String::new()),
    }
}

fn restore(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Restore(text.into()),
    }
}

/// Apply one command as the quorum would, under its own head tag.
fn apply(db: &mut Db, branch: u32, id: u64, action: Action) -> String {
    let tag = digest(&format!("head/{id}/{branch}"));
    let base = db.view(branch, branch, None).unwrap();
    db.apply_replicated(branch, &Request { id, base, action }, &tag)
        .unwrap();
    tag
}

fn seed(db: &mut Db) -> String {
    apply(
        db,
        0,
        1,
        Action::Update(vec![put(1, 30, "red red"), put(2, 30, "ash ash")]),
    )
}

fn install(donor: &mut Db, learner: &mut Db, slot: u64, tag: &str) {
    let image = donor.image(slot, tag).unwrap();
    learner.install_image(&image, slot, tag).unwrap();
}

fn text(term: &str) -> Query {
    Query {
        start: 0,
        end: 255,
        text: Some(term.into()),
        select: Select::Latest,
    }
}

fn all() -> Query {
    Query {
        start: 0,
        end: 255,
        text: None,
        select: Select::All,
    }
}

/// Every served answer must agree, not just the recorded pin.
fn agree(donor: &mut Db, learner: &mut Db, actor: u32, branch: u32) {
    let a = donor.view(actor, branch, None).unwrap();
    let b = learner.view(actor, branch, None).unwrap();
    assert_eq!(a, b);
    for q in [text("red"), text("green"), text("blue"), all()] {
        assert_eq!(
            donor.page(actor, &a, &q, None, 16).unwrap(),
            learner.page(actor, &b, &q, None, 16).unwrap()
        );
    }
    assert_eq!(
        donor.feed(actor, &a, None, 16).unwrap(),
        learner.feed(actor, &b, None, 16).unwrap()
    );
    for key in 0..10u8 {
        assert_eq!(
            donor.point(actor, &a, key, Select::Latest).unwrap(),
            learner.point(actor, &b, key, Select::Latest).unwrap()
        );
    }
}

/// Rewrite one payload, inserting the entity when the image lacks it.
fn set(request: &mut CommitRequest, entity: &str, payload: &str) {
    let operation = Operation::Put {
        payload: payload.into(),
    };
    match request.mutations.iter_mut().find(|m| m.entity == entity) {
        Some(mutation) => mutation.operation = operation,
        None => request.mutations.push(Mutation {
            entity: entity.into(),
            event_time: None,
            operation,
        }),
    }
}

fn drop_entity(request: &mut CommitRequest, entity: &str) {
    request.mutations.retain(|m| m.entity != entity);
}

/// Any error is a refusal, and a refusal never advances the prefix.
fn refused(learner: &mut Db, image: &Image, slot: u64, tag: &str) {
    let before = learner.applied();
    assert!(learner.install_image(image, slot, tag).is_err());
    assert_eq!(learner.applied(), before);
}

mod export;
mod install;
