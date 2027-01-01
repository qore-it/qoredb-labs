use crate::{Cut, Error, PageLimits, Selector, StoreId};

use super::super::Resolvers;
use super::support::{commit_request, create, put, request, restore};

#[test]
fn rollback_refuses_without_partial_group() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("db");
    let mut db = create(&root);
    db.commit(&commit_request(
        "seed",
        vec![put("live", "v1"), put("other-seed", "s")],
    ))
    .unwrap();
    let pool = Resolvers::new(true).unwrap();
    let base = db.pin(None).unwrap();
    let before = db.info().unwrap();
    let first = request("rollback/first", vec![], vec![put("other", "o")]);
    let invalid = request("rollback/invalid", vec![], vec![]);
    assert!(matches!(
        pool.transact(&mut db, vec![(base, first.clone()), (base, invalid)]),
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("rollback/first").unwrap(), None);
    assert!(db.point(base, "other", Selector::Latest).unwrap().is_none());
    assert!(
        db.feed(base, before.head, PageLimits::default())
            .unwrap()
            .items
            .is_empty()
    );

    let changed = request("rollback/first", vec![], vec![put("other", "different")]);
    assert!(matches!(
        pool.transact(&mut db, vec![(base, first.clone()), (base, changed)]),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("rollback/first").unwrap(), None);
    assert!(db.point(base, "other", Selector::Latest).unwrap().is_none());

    let restore_request = request("rollback/restore", vec![], vec![restore("live", "v2")]);
    assert!(matches!(
        pool.transact(
            &mut db,
            vec![(base, first.clone()), (base, restore_request)]
        ),
        Err(Error::Invalid(
            "restore requires a currently deleted entity"
        ))
    ));
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("rollback/first").unwrap(), None);
    assert_eq!(db.outcome("rollback/restore").unwrap(), None);
    assert!(db.point(base, "other", Selector::Latest).unwrap().is_none());

    let future = Cut {
        store_id: base.store_id,
        sequence: base.sequence + 1,
    };
    assert!(matches!(
        pool.transact(
            &mut db,
            vec![
                (base, first.clone()),
                (
                    future,
                    request("rollback/future", vec![], vec![put("x", "x")])
                )
            ]
        ),
        Err(Error::Invalid(_))
    ));
    let foreign = Cut {
        store_id: StoreId([0x5a; 16]),
        sequence: base.sequence,
    };
    assert!(matches!(
        pool.transact(
            &mut db,
            vec![
                (base, first.clone()),
                (
                    foreign,
                    request("rollback/foreign", vec![], vec![put("x", "x")])
                )
            ]
        ),
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.info().unwrap(), before);
    assert_eq!(db.outcome("rollback/first").unwrap(), None);

    let done = pool.transact(&mut db, vec![(base, first.clone())]).unwrap();
    assert_eq!(done.accepted, 1);
    assert_eq!(done.outcomes[0].sequence, Some(base.sequence + 1));
    assert_eq!(done.outcomes[0].base, Some(base.sequence));
    let cut = db.pin(None).unwrap();
    assert_eq!(cut.sequence, base.sequence + 1);
    assert_eq!(
        db.outcome("rollback/first").unwrap(),
        Some(done.outcomes[0].clone())
    );
    assert_eq!(
        db.point(cut, "other", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("o")
    );
    // A range guard still reads the committed entity after the failure.
    assert_eq!(
        db.point(cut, "live", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("v1")
    );
}
