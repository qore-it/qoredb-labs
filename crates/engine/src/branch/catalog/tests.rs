use super::*;
use crate::branch::read::LocalFrame;
use crate::{
    CommitRequest, Mutation, Operation, PageLimits, Selector, StoreOptions, TransactionRequest,
};
use redb::ReadableTable;

fn put(key: &str, value: &str) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(10),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

fn pair() -> (tempfile::TempDir, Store, BranchInfo, BranchInfo) {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Store::create(dir.path().join("store"), StoreOptions::default()).unwrap();
    db.commit(&CommitRequest {
        request_id: "create".into(),
        mutations: vec![put("other", "x"), put("key", "parent")],
    })
    .unwrap();
    let cut = db.branch_pin("main", None).unwrap();
    let a = db.fork("a", &cut).unwrap();
    let b = db.fork("b", &cut).unwrap();
    for branch in [&a, &b] {
        let request = TransactionRequest {
            request_id: "change".into(),
            conditions: vec![],
            mutations: vec![put("key", &branch.name)],
        };
        db.branch_transact(&db.branch_pin(&branch.name, None).unwrap(), &request)
            .unwrap();
    }
    (dir, db, a, b)
}

#[test]
fn missing_overlay_cannot_fall_back_to_the_parent() {
    for damage in ["history", "time", "decision", "body", "head"] {
        let (_dir, db, original, _) = pair();
        let pin = db.branch_pin("a", None).unwrap();
        let owner = original.created.serial;
        let tx = db.begin_write().unwrap();
        match damage {
            "history" => {
                tx.open_table(VERSIONS)
                    .unwrap()
                    .remove((owner, "key", 2))
                    .unwrap();
            }
            "time" => {
                tx.open_table(TIMES)
                    .unwrap()
                    .remove((owner, "key", 10, 2))
                    .unwrap();
            }
            "decision" => {
                tx.open_table(DECISIONS)
                    .unwrap()
                    .remove((owner, "change"))
                    .unwrap();
            }
            "body" => {
                tx.open_table(FRAMES).unwrap().remove((owner, 2)).unwrap();
            }
            _ => {
                tx.open_table(NAMES)
                    .unwrap()
                    .insert("a", encode(&original).unwrap().as_slice())
                    .unwrap();
            }
        }
        tx.commit().unwrap();
        assert!(
            matches!(
                db.branch_point(&pin, "key", Selector::Latest),
                Err(Error::Corrupt(_))
            ),
            "{damage}"
        );
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn swapped_sibling_frame_cannot_satisfy_an_exact_pin() {
    let (_dir, db, a, b) = pair();
    let pin = db.branch_pin("a", None).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut frames = tx.open_table(FRAMES).unwrap();
        let bytes = frames
            .get((b.created.serial, 2))
            .unwrap()
            .unwrap()
            .value()
            .to_vec();
        frames
            .insert((a.created.serial, 2), bytes.as_slice())
            .unwrap();
    }
    tx.commit().unwrap();
    assert!(matches!(
        db.branch_point(
            &pin,
            "key",
            Selector::Exact(VersionId {
                transaction: 2,
                ordinal: 0
            })
        ),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn resealed_predecessor_cannot_change_a_durable_commit() {
    let (_dir, db, a, _) = pair();
    let pin = db.branch_pin("a", None).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut frames = tx.open_table(FRAMES).unwrap();
        let key = (a.created.serial, 2);
        let mut group: LocalFrame = decode(frames.get(key).unwrap().unwrap().value()).unwrap();
        group.transaction.events[0]
            .predecessor
            .as_mut()
            .unwrap()
            .ordinal = 0;
        frames
            .insert(key, encode(&group).unwrap().as_slice())
            .unwrap();
    }
    tx.commit().unwrap();
    assert!(matches!(
        db.branch_audit(&pin, 1, PageLimits::default()),
        Err(Error::Corrupt(_))
    ));
}
