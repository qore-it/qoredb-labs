use std::sync::{Arc, Mutex};

use super::*;
use crate::handoff::{
    Node,
    owner::{Call, Owner, Response},
};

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

fn fixture(test: impl Fn(Db, Cluster, &Path)) {
    for arm in [Plan::Delta, Plan::Roots, Plan::Adaptive] {
        let dir = tempfile::tempdir().unwrap();
        let owners = Cluster(
            ["a", "b"]
                .map(|name| Arc::new(Mutex::new(Owner::create(&dir.path().join(name)).unwrap()))),
        );
        let path = dir.path().join("catalog");
        let db = BranchStore::create(&path, arm, owners.clone()).unwrap();
        test(db, owners, &path);
    }
}

fn put_doc(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}
fn seed(db: &mut Db) -> View {
    let base = db.view(0, 0, None).unwrap();
    let action = Action::Update(vec![
        put_doc(1, 30, "red"),
        put_doc(2, 30, "red red ash ash"),
    ]);
    db.commit(
        0,
        &Request {
            id: 1,
            base,
            action,
        },
    )
    .unwrap();
    db.view(0, 0, None).unwrap()
}

fn submit(db: &mut Db, branch: u32, id: u64, action: Action) -> Result<Receipt> {
    let base = db.view(branch, branch, None)?;
    db.commit(branch, &Request { id, base, action })
}

fn query() -> Query {
    Query {
        start: 0,
        end: 255,
        text: Some("RED".into()),
        select: Select::Latest,
    }
}

#[test]
fn a_branch_catalog_does_not_open_through_the_unscoped_publisher() {
    fixture(|db, owners, path| {
        drop(db);
        assert!(matches!(
            Publisher::recover(path, owners),
            Err(Fault::Scope)
        ));
    });
}

#[test]
fn private_updates_rebuild_by_key_and_seek_by_time_not_by_history_depth() {
    let dir = tempfile::tempdir().unwrap();
    let owners = Cluster(
        ["a", "b"].map(|name| Arc::new(Mutex::new(Owner::create(&dir.path().join(name)).unwrap()))),
    );
    let path = dir.path().join("catalog");
    let mut db = Db::create(&path, Plan::Delta, owners).unwrap();
    let pin = seed(&mut db);
    submit(
        &mut db,
        0,
        2,
        Action::Fork {
            child: 12,
            owner: 12,
        },
    )
    .unwrap();
    for i in 3..=70 {
        submit(
            &mut db,
            12,
            i,
            Action::Update(vec![put_doc(1, -(i as i64), "blue")]),
        )
        .unwrap();
    }
    let before = db.view(12, 12, None).unwrap();
    db.invalidate(0, 12).unwrap();
    db.take_work();
    db.rebuild(0, 12).unwrap();
    assert_eq!(db.take_work().1.rebuild_groups, 1);
    let after = db.view(12, 12, None).unwrap();
    let selected = db
        .point(12, &after, 1, Select::Effective(-4))
        .unwrap()
        .document
        .unwrap();
    assert_eq!(selected.id.transaction, 4);
    assert_eq!(db.take_work().1.fetched_groups, 1);
    assert_eq!(
        db.point(12, &after, 1, Select::Effective(30))
            .unwrap()
            .document
            .unwrap()
            .id
            .transaction,
        pin.cut.through
    );
    db.take_work();
    let history = Query {
        select: Select::All,
        text: None,
        start: 1,
        end: 2,
    };
    let mut cursor = None;
    let mut ids = vec![];
    loop {
        let page = db.page(12, &before, &history, cursor.as_ref(), 7).unwrap();
        assert!(db.take_work().1.fetched_groups <= 7);
        ids.extend(page.items.iter().map(|hit| hit.doc.id.transaction));
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids, std::iter::once(1).chain(3..=70).collect::<Vec<_>>());
}

#[test]
fn stale_base_and_mixed_continuations_cannot_advance() {
    fixture(|mut db, _, _| {
        let pin = seed(&mut db);
        let page = db.page(0, &pin, &query(), None, 1).unwrap();
        assert_eq!(
            page.items[0].score,
            Some(Score {
                numerator: 20,
                denominator: 31
            })
        );
        let mut cursor = page.next.unwrap();
        let request = Request {
            id: 2,
            base: pin.clone(),
            action: Action::Update(vec![put_doc(1, 5, "blue")]),
        };
        let receipt = db.commit(0, &request).unwrap();
        assert_eq!(db.commit(0, &request), Ok(receipt));
        assert_eq!(
            db.commit(
                0,
                &Request {
                    id: 3,
                    ..request.clone()
                }
            ),
            Err(Error::Conflict)
        );
        let latest = db.view(0, 0, None).unwrap();
        assert_eq!(
            db.page(0, &latest, &query(), Some(&cursor), 1),
            Err(Error::Stale)
        );
        let other = Query {
            start: 2,
            ..query()
        };
        assert_eq!(
            db.page(0, &pin, &other, Some(&cursor), 1),
            Err(Error::Stale)
        );
        assert_eq!(db.feed(0, &pin, Some(&cursor), 1), Err(Error::Stale));
        assert_eq!(
            db.page(0, &pin, &query(), Some(&cursor), 1).unwrap().items[0]
                .doc
                .key,
            2
        );
        cursor.offset += 1;
        assert_eq!(
            db.page(0, &pin, &query(), Some(&cursor), 1),
            Err(Error::Stale)
        );
        assert_eq!(
            db.point(0, &latest, 1, Select::Effective(4))
                .unwrap()
                .document,
            None
        );
        assert_eq!(
            db.point(0, &latest, 1, Select::Effective(30))
                .unwrap()
                .document
                .unwrap()
                .id
                .transaction,
            1
        );
        assert_eq!(
            db.point(0, &latest, 1, Select::Latest)
                .unwrap()
                .document
                .unwrap()
                .id
                .transaction,
            2
        );
    });
}

#[test]
fn old_forks_inherit_an_override_without_later_writes_or_identity_changes() {
    fixture(|mut db, owners, path| {
        let old = seed(&mut db);
        submit(&mut db, 0, 2, Action::Update(vec![put_doc(1, 35, "blue")])).unwrap();
        db.take_work();
        db.commit(
            0,
            &Request {
                id: 3,
                base: old.clone(),
                action: Action::Fork { child: 1, owner: 1 },
            },
        )
        .unwrap();
        assert_eq!(db.take_work().1.blocks, 0);
        submit(&mut db, 1, 4, Action::Update(vec![put_doc(2, 31, "green")])).unwrap();
        submit(&mut db, 1, 5, Action::Fork { child: 2, owner: 2 }).unwrap();
        submit(
            &mut db,
            1,
            6,
            Action::Update(vec![put_doc(2, 31, "updated")]),
        )
        .unwrap();
        submit(&mut db, 2, 7, Action::Update(vec![put_doc(1, 36, "mine")])).unwrap();
        drop(db);
        let mut db = BranchStore::recover(path, owners, 0).unwrap();
        let child = db.view(2, 2, None).unwrap();
        assert_eq!(db.view(1, 2, None), Err(Error::Forbidden));
        assert_eq!(
            db.point(0, &child, 2, Select::Latest),
            Err(Error::Forbidden)
        );
        let doc = db
            .point(2, &child, 2, Select::Latest)
            .unwrap()
            .document
            .unwrap();
        assert_eq!(doc.edit, Edit::Put("green".into()));
        assert_eq!(
            doc.previous,
            Some(VersionId {
                transaction: 1,
                ordinal: 1
            })
        );
        assert_eq!(
            db.point(
                2,
                &child,
                1,
                Select::Exact(VersionId {
                    transaction: 2,
                    ordinal: 0
                })
            )
            .unwrap()
            .document,
            None
        );
        let positions: Vec<_> = db
            .feed(2, &child, None, 64)
            .unwrap()
            .items
            .into_iter()
            .map(|d| d.position)
            .collect();
        assert_eq!(positions, [1, 4, 7]);
        assert_eq!(db.page(0, &old, &query(), None, 4).unwrap().items.len(), 2);
    });
}

#[test]
fn policy_survives_reopen_and_cannot_resurrect_erased_payloads() {
    fixture(|mut db, owners, path| {
        let old = seed(&mut db);
        submit(&mut db, 0, 2, Action::Policy(Rule::Deny(2, true))).unwrap();
        assert_eq!(db.page(0, &old, &query(), None, 1), Err(Error::Stale));
        let denied = db.view(0, 0, Some(old.cut.clone())).unwrap();
        assert_eq!(
            db.page(0, &denied, &query(), None, 2).unwrap().items.len(),
            1
        );
        assert_eq!(
            db.feed(0, &denied, None, 1).unwrap().items[0].changes[1].edit,
            Edit::Denied
        );
        submit(&mut db, 0, 3, Action::Policy(Rule::Erase(2))).unwrap();
        submit(&mut db, 0, 4, Action::Policy(Rule::Deny(2, false))).unwrap();
        drop(db);
        assert!(matches!(
            BranchStore::recover(path, owners.clone(), 5),
            Err(Error::Stale)
        ));
        let mut db = BranchStore::recover(path, owners, 4).unwrap();
        let protected = db.view(0, 0, Some(old.cut)).unwrap();
        assert_eq!(
            db.point(0, &protected, 2, Select::Latest)
                .unwrap()
                .document
                .unwrap()
                .edit,
            Edit::Erased
        );
        let edit = Action::Update(vec![put_doc(2, 80, "not-a-restore")]);
        assert_eq!(submit(&mut db, 0, 5, edit), Err(Error::Erased));
        assert_eq!(
            db.feed(0, &protected, None, 1).unwrap().items[0].changes[1].edit,
            Edit::Erased
        );
        assert_eq!(
            db.page(0, &protected, &query(), None, 1).unwrap().items[0].score,
            Some(Score {
                numerator: 4,
                denominator: 8
            })
        );
    });
}

#[test]
fn explicit_rebuild_does_not_treat_a_missing_or_misdirected_index_as_absence() {
    fixture(|mut db, owners, path| {
        let original = seed(&mut db);
        let old = db.anchor(0, &original.cut).unwrap().unwrap();
        let dir = db.directory(&original, &old).unwrap();
        let link = &dir[&0].base;
        let mut wrong = link.clone();
        wrong.checksum = digest("different");
        assert_eq!(db.fetch_block(&wrong), Err(Error::Gap));
        db.invalidate(0, 0).unwrap();
        drop(db);
        let mut db = BranchStore::recover(path, owners, 0).unwrap();
        let gap = db.view(0, 0, None).unwrap();
        assert_eq!(db.page(0, &gap, &query(), None, 1), Err(Error::Gap));
        assert_eq!(db.point(0, &gap, 6, Select::Latest), Err(Error::Gap));
        assert_eq!(db.feed(0, &gap, None, 1).unwrap().items.len(), 1);
        assert_eq!(db.rebuild(1, 0), Err(Error::Forbidden));
        db.rebuild(0, 0).unwrap();
        let new = db.view(0, 0, None).unwrap();
        assert_eq!(new.cut.through, original.cut.through);
        assert_eq!(
            db.page(0, &new, &query(), None, 10).unwrap().items,
            db.page(0, &original, &query(), None, 10).unwrap().items
        );
    });
}
