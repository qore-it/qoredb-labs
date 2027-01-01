use crate::{Conflict, Selector, TransactionStatus};

use super::super::Resolvers;
use super::support::{
    absent, commit_request, compare_pools, head, open, put, range, request, seeded_copies,
    unchanged,
};

#[test]
fn hot_key_reports_head_condition_before_implicit_write() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = commit_request("seed", vec![put("seed", "s")]);
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &[seed]);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let inputs: Vec<_> = (0..4)
        .map(|i| {
            (
                base,
                request(
                    &format!("hot/{i}"),
                    vec![range("site/0100", "site/0200"), head()],
                    vec![put("site/0001/x", &format!("v{i}"))],
                ),
            )
        })
        .collect();
    let (outcomes, accepted) = compare_pools(
        &one,
        &four,
        &mut one_db,
        &mut four_db,
        &mut scalar_db,
        &inputs,
    );
    assert_eq!(accepted, 1);
    assert_eq!(outcomes[0].status, TransactionStatus::Committed);
    assert_eq!(outcomes[0].sequence, Some(2));
    assert_eq!(outcomes[0].checked_through, 1);
    for (i, outcome) in outcomes.iter().enumerate().skip(1) {
        assert_eq!(outcome.request_id, format!("hot/{i}"));
        assert_eq!(outcome.status, TransactionStatus::Conflict);
        assert_eq!(outcome.conflict, Some(Conflict::Condition { index: 1 }));
        assert_eq!(outcome.sequence, None);
        assert_eq!(outcome.events, 0);
        assert_eq!(outcome.checked_through, 2);
    }
    let cut = one_db.pin(None).unwrap();
    let entities = ["site/0001/x", "seed"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    assert_eq!(
        one_db
            .point(cut, "site/0001/x", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("v0")
    );
}

#[test]
fn earliest_condition_precedes_later_condition_and_implicit_write() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = commit_request("seed", vec![put("seed", "s")]);
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &[seed]);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    let old = one_db.pin(Some(0)).unwrap();
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let inputs = vec![
        (
            base,
            request(
                "order/write",
                vec![],
                vec![put("site/0005/x", "v"), put("seed", "changed")],
            ),
        ),
        (
            base,
            request(
                "order/head-first",
                vec![head(), range("site/0000", "site/1024")],
                vec![],
            ),
        ),
        (
            base,
            request(
                "order/later-head",
                vec![range("site/0000", "site/1024"), head()],
                vec![],
            ),
        ),
        (
            base,
            request(
                "order/head-vs-write",
                vec![head()],
                vec![put("other", "never")],
            ),
        ),
        (
            old,
            request("order/first-fails", vec![absent("seed"), head()], vec![]),
        ),
    ];
    let (outcomes, accepted) = compare_pools(
        &one,
        &four,
        &mut one_db,
        &mut four_db,
        &mut scalar_db,
        &inputs,
    );
    assert_eq!(accepted, 1);
    assert_eq!(outcomes[0].status, TransactionStatus::Committed);
    assert_eq!(outcomes[0].sequence, Some(2));
    for (i, outcome) in outcomes.iter().enumerate().skip(1) {
        assert_eq!(outcome.status, TransactionStatus::Conflict, "{i}");
    }
    assert_eq!(outcomes[1].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[2].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[3].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[4].conflict, Some(Conflict::Condition { index: 0 }));
    let cut = one_db.pin(None).unwrap();
    let entities = ["seed", "site/0005/x", "other"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    assert!(
        one_db
            .point(cut, "other", Selector::Latest)
            .unwrap()
            .is_none()
    );
}

#[test]
fn rejected_predecessor_writes_are_ignored() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = commit_request("seed", vec![put("seed", "s")]);
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &[seed]);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let inputs = vec![
        (
            base,
            request("rej/a", vec![absent("x")], vec![put("x", "a")]),
        ),
        (
            base,
            request("rej/b", vec![absent("seed")], vec![put("y", "b")]),
        ),
        (
            base,
            request(
                "rej/c",
                vec![super::support::empty("y", "z"), unchanged("x")],
                vec![],
            ),
        ),
        (
            base,
            request(
                "rej/d",
                vec![super::support::empty("y", "z")],
                vec![put("w", "d")],
            ),
        ),
    ];
    let (outcomes, accepted) = compare_pools(
        &one,
        &four,
        &mut one_db,
        &mut four_db,
        &mut scalar_db,
        &inputs,
    );
    assert_eq!(accepted, 1 | 8);
    assert_eq!(outcomes[0].status, TransactionStatus::Committed);
    assert_eq!(outcomes[0].sequence, Some(2));
    assert_eq!(outcomes[1].status, TransactionStatus::Conflict);
    assert_eq!(outcomes[1].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[2].status, TransactionStatus::Conflict);
    assert_eq!(outcomes[2].conflict, Some(Conflict::Condition { index: 1 }));
    assert_eq!(outcomes[2].checked_through, 2);
    assert_eq!(outcomes[3].status, TransactionStatus::Committed);
    assert_eq!(outcomes[3].sequence, Some(3));
    assert_eq!(outcomes[3].checked_through, 2);
    let cut = one_db.pin(None).unwrap();
    let entities = ["seed", "x", "y", "w"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    assert!(one_db.point(cut, "y", Selector::Latest).unwrap().is_none());
    assert!(one_db.point(cut, "x", Selector::Latest).unwrap().is_some());
}
