use crate::{Conflict, Error, PageLimits, Selector, TransactionStatus};

use super::super::Resolvers;
use super::support::{
    absent, commit_request, create, delete, head, open, put, request, unchanged, version,
};

#[test]
fn duplicate_intent_and_changed_retries_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("db");
    let mut db = create(&root);
    db.commit(&commit_request("seed", vec![put("seed", "s")]))
        .unwrap();
    let base1 = db.pin(None).unwrap();
    let original = request("dup/prior", vec![absent("p")], vec![put("p", "v1")]);
    let original_outcome = db.transact(base1, &original).unwrap();
    assert_eq!(original_outcome.sequence, Some(2));
    let base2 = db.pin(None).unwrap();
    let pool = Resolvers::new(true).unwrap();
    let a = request("dup/group", vec![absent("a")], vec![put("a", "v1")]);
    let mut changed_body = a.clone();
    changed_body.mutations = vec![put("a", "v2")];
    let mut changed_conditions = a.clone();
    changed_conditions.conditions.push(head());

    let before = db.info().unwrap();
    assert!(matches!(
        pool.transact(&mut db, vec![(base2, a.clone()), (base2, changed_body)]),
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        pool.transact(
            &mut db,
            vec![(base2, a.clone()), (base2, changed_conditions)]
        ),
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        pool.transact(&mut db, vec![(base2, a.clone()), (base1, a.clone())]),
        Err(Error::RequestConflict)
    ));
    let mut changed_prior_body = original.clone();
    changed_prior_body.mutations = vec![put("p", "v2")];
    let mut changed_prior_conditions = original.clone();
    changed_prior_conditions.conditions.push(head());
    let changed_prior_base = request(
        "dup/prior",
        original.conditions.clone(),
        original.mutations.clone(),
    );
    for (base, changed) in [
        (base1, changed_prior_body),
        (base1, changed_prior_conditions),
        (base2, changed_prior_base),
    ] {
        assert!(matches!(
            pool.transact(&mut db, vec![(base, changed)]),
            Err(Error::RequestConflict)
        ));
    }
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("dup/group").unwrap(), None);
    assert_eq!(
        db.outcome("dup/prior").unwrap(),
        Some(original_outcome.clone())
    );
    assert!(db.point(base2, "a", Selector::Latest).unwrap().is_none());

    let rollback = request("dup/rollback", vec![], vec![put("rb", "v")]);
    let mut conflicting = rollback.clone();
    conflicting.mutations = vec![put("rb", "different")];
    assert!(matches!(
        pool.transact(
            &mut db,
            vec![(base2, rollback.clone()), (base2, conflicting)]
        ),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("dup/rollback").unwrap(), None);
    assert!(db.point(base2, "rb", Selector::Latest).unwrap().is_none());

    let done = pool.transact(&mut db, vec![(base2, a.clone())]).unwrap();
    assert_eq!(done.accepted, 1);
    assert_eq!(done.outcomes[0].sequence, Some(3));
    assert_eq!(
        db.outcome("dup/prior").unwrap(),
        Some(original_outcome.clone())
    );
    let retry = pool
        .transact(&mut db, vec![(base1, original.clone())])
        .unwrap();
    assert_eq!(retry.accepted, 0);
    assert_eq!(retry.outcomes, vec![original_outcome.clone()]);
    let mut changed = original.clone();
    changed.mutations = vec![put("p", "v3")];
    assert!(matches!(
        pool.transact(&mut db, vec![(base1, changed)]),
        Err(Error::RequestConflict)
    ));
}

#[test]
fn outputs_reopen_feed_and_pins_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("db");
    let mut db = create(&root);
    db.commit(&commit_request(
        "seed",
        vec![put("doc", "v1"), put("old", "o1")],
    ))
    .unwrap();
    let old_cut = db.pin(None).unwrap();
    assert_eq!(old_cut.sequence, 1);
    let pool = Resolvers::new(true).unwrap();
    let write = request(
        "out/write",
        vec![unchanged("doc")],
        vec![put("doc", "v2"), put("new", "n1")],
    );
    let inputs = vec![
        (old_cut, write.clone()),
        (
            old_cut,
            request("out/read", vec![absent("missing")], vec![]),
        ),
        (
            old_cut,
            request("out/second", vec![absent("row")], vec![put("row", "r1")]),
        ),
        (
            old_cut,
            request("out/conflict", vec![absent("doc")], vec![put("never", "x")]),
        ),
        (old_cut, write.clone()),
        (
            old_cut,
            request(
                "out/delete",
                vec![version("old", 1, 1)],
                vec![delete("old", "gone")],
            ),
        ),
    ];
    let done = pool.transact(&mut db, inputs.clone()).unwrap();
    assert_eq!(done.accepted, 37);
    assert_eq!(done.outcomes.len(), 6);
    let info = db.info().unwrap();
    let store_id = info.store_id;
    assert_eq!(
        done.outcomes[0],
        crate::TransactionOutcome {
            store_id,
            request_id: "out/write".into(),
            base: Some(1),
            checked_through: 1,
            status: TransactionStatus::Committed,
            sequence: Some(2),
            events: 2,
            conflict: None,
        }
    );
    assert_eq!(done.outcomes[0].request_id, "out/write");
    assert_eq!(done.outcomes[1].status, TransactionStatus::ReadOnly);
    assert_eq!(done.outcomes[1].base, Some(1));
    assert_eq!(done.outcomes[1].checked_through, 2);
    assert_eq!(done.outcomes[1].sequence, None);
    assert_eq!(done.outcomes[1].events, 0);
    assert_eq!(done.outcomes[1].conflict, None);
    assert_eq!(done.outcomes[2].status, TransactionStatus::Committed);
    assert_eq!(done.outcomes[2].sequence, Some(3));
    assert_eq!(done.outcomes[2].checked_through, 2);
    assert_eq!(done.outcomes[3].status, TransactionStatus::Conflict);
    assert_eq!(
        done.outcomes[3].conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(done.outcomes[3].checked_through, 3);
    assert_eq!(done.outcomes[4], done.outcomes[0]);
    assert_eq!(done.outcomes[5].status, TransactionStatus::Committed);
    assert_eq!(done.outcomes[5].sequence, Some(4));
    assert_eq!(done.outcomes[5].checked_through, 3);
    assert_eq!(done.outcomes[5].events, 1);
    assert_eq!(info.head, 4);
    assert_eq!(info.events, 6);

    let at2 = db.pin(Some(2)).unwrap();
    let at3 = db.pin(Some(3)).unwrap();
    let current = db.pin(None).unwrap();
    assert_eq!(
        db.point(old_cut, "doc", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("v1")
    );
    assert!(
        db.point(old_cut, "new", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        db.point(at2, "doc", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("v2")
    );
    assert_eq!(
        db.point(at2, "new", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("n1")
    );
    assert!(db.point(at2, "row", Selector::Latest).unwrap().is_none());
    assert_eq!(
        db.point(at3, "row", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("r1")
    );
    let deleted = db.point(current, "old", Selector::Latest).unwrap().unwrap();
    assert!(deleted.operation.is_deleted());
    assert_eq!(
        deleted.prior_live,
        Some(crate::VersionId {
            transaction: 1,
            ordinal: 1
        })
    );
    let feed_old = db.feed(old_cut, 0, PageLimits::default()).unwrap();
    assert_eq!(feed_old.items.len(), 1);
    assert!(
        db.feed(old_cut, 1, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );
    let feed_new = db
        .feed(
            current,
            1,
            PageLimits {
                rows: 16,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert!(feed_new.next.is_none());
    assert_eq!(
        feed_new
            .items
            .iter()
            .map(|tx| (tx.request_id.as_str(), tx.sequence, tx.events.len()))
            .collect::<Vec<_>>(),
        vec![
            ("out/write", 2, 2),
            ("out/second", 3, 1),
            ("out/delete", 4, 1)
        ]
    );
    assert_eq!(
        db.feed(at2, 1, PageLimits::default()).unwrap().items.len(),
        1
    );
    assert!(
        db.feed(at2, 2, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );
    for (i, outcome) in done.outcomes.iter().enumerate() {
        let id = inputs[i].1.request_id.as_str();
        assert_eq!(db.outcome(id).unwrap().as_ref(), Some(outcome));
    }
    assert_eq!(db.outcome("unknown").unwrap(), None);
    let audit = db
        .audit_page(
            current,
            0,
            PageLimits {
                rows: 64,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert_eq!(audit.transactions, 4);
    assert_eq!(audit.events, 6);
    assert!(audit.next.is_none());

    drop(db);
    let mut db = open(&root);
    assert_eq!(db.info().unwrap(), info);
    let current = db.pin(None).unwrap();
    assert_eq!(current.sequence, 4);
    for (i, outcome) in done.outcomes.iter().enumerate() {
        let id = inputs[i].1.request_id.as_str();
        assert_eq!(db.outcome(id).unwrap().as_ref(), Some(outcome));
    }
    assert_eq!(
        db.point(old_cut, "doc", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("v1")
    );
    assert!(
        db.point(old_cut, "row", Selector::Latest)
            .unwrap()
            .is_none()
    );
    let replayed = pool.transact(&mut db, inputs.clone()).unwrap();
    assert_eq!(replayed.outcomes, done.outcomes);
    assert_eq!(replayed.accepted, 0);
    assert_eq!(db.info().unwrap(), info);
    let mut changed = write;
    changed.mutations[0] = put("doc", "changed");
    assert!(matches!(
        pool.transact(&mut db, vec![(old_cut, changed)]),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap(), info);
}
