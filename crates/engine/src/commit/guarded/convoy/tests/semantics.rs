use crate::{Conflict, PageLimits, Selector, TransactionStatus, VersionId};

use super::super::Resolvers;
use super::support::{
    absent, commit_request, compare_pools, delete, empty, head, open, put, range, request,
    seeded_copies, unchanged, version,
};

#[test]
fn cross_range_boundaries_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = commit_request(
        "seed",
        vec![
            put("site/1023/h", "r0"),
            put("site/1024/h", "r1"),
            put("site/2047/h", "r1b"),
            put("site/2048/h", "r2"),
            put("site/3071/h", "r2b"),
            put("site/3072/h", "r3"),
        ],
    );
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
            request(
                "x/0",
                vec![range("site/0000", "site/1024")],
                vec![put("site/0002/a", "a")],
            ),
        ),
        (
            base,
            request(
                "x/1",
                vec![range("site/1024", "site/2048")],
                vec![put("site/1024/a", "a")],
            ),
        ),
        (
            base,
            request(
                "x/2",
                vec![range("site/2048", "site/3072")],
                vec![put("site/2049/a", "a")],
            ),
        ),
        (
            base,
            request(
                "x/3",
                vec![range("site/3072", "site/4096")],
                vec![put("site/3072/a", "a")],
            ),
        ),
        (
            base,
            request("x/all", vec![range("site/0000", "site/4096")], vec![]),
        ),
        (
            base,
            request("x/left-edge", vec![range("site/1023", "site/1024")], vec![]),
        ),
        (
            base,
            request("x/mid", vec![range("site/1024", "site/2048")], vec![]),
        ),
        (
            base,
            request("x/last", vec![range("site/3072", "site/4096")], vec![]),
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
    assert_eq!(accepted, 15);
    for (i, outcome) in outcomes[..4].iter().enumerate() {
        assert_eq!(outcome.request_id, format!("x/{i}"));
        assert_eq!(outcome.status, TransactionStatus::Committed);
        assert_eq!(outcome.sequence, Some(base.sequence + 1 + i as u64));
    }
    assert_eq!(outcomes[4].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[5].status, TransactionStatus::ReadOnly);
    assert_eq!(outcomes[6].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[7].conflict, Some(Conflict::Condition { index: 0 }));

    let next_base = one_db.pin(None).unwrap();
    assert_eq!(next_base.sequence, base.sequence + 4);
    let inputs = vec![
        (
            next_base,
            request("x/span-pass", vec![range("site/1024", "site/3072")], vec![]),
        ),
        (
            next_base,
            request(
                "x/span-write",
                vec![range("site/1024", "site/3072")],
                vec![put("site/1500/x", "v")],
            ),
        ),
        (
            next_base,
            request(
                "x/span-conflict",
                vec![range("site/1024", "site/3072")],
                vec![],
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
    assert_eq!(accepted, 2);
    assert_eq!(outcomes[0].status, TransactionStatus::ReadOnly);
    assert_eq!(outcomes[1].status, TransactionStatus::Committed);
    assert_eq!(outcomes[2].conflict, Some(Conflict::Condition { index: 0 }));
    let cut = one_db.pin(None).unwrap();
    let entities = [
        "site/1023/h",
        "site/1024/h",
        "site/2047/h",
        "site/2048/h",
        "site/3071/h",
        "site/3072/h",
        "site/0002/a",
        "site/1024/a",
        "site/2049/a",
        "site/3072/a",
        "site/1500/x",
    ];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    assert!(
        one_db
            .point(base, "site/0002/a", Selector::Latest)
            .unwrap()
            .is_none()
    );
    let feed = one_db
        .feed(cut, base.sequence, PageLimits::default())
        .unwrap();
    assert_eq!(
        feed.items
            .iter()
            .map(|tx| tx.request_id.as_str())
            .collect::<Vec<_>>(),
        ["x/0", "x/1", "x/2", "x/3", "x/span-write"]
    );
}

#[test]
fn phantom_empty_and_tombstone_guards_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let seeds = vec![
        commit_request("seed1", vec![put("live/x", "v1"), put("dead/x", "v1")]),
        commit_request("seed2", vec![delete("dead/x", "gone")]),
    ];
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &seeds);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    let stale = one_db.pin(Some(1)).unwrap();
    assert_eq!(base.sequence, 2);
    assert_eq!(stale.sequence, 1);
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();

    let inputs = vec![
        (base, request("p/write", vec![], vec![put("p/1", "v")])),
        (base, request("p/range", vec![range("p/", "q")], vec![])),
        (base, request("p/empty", vec![empty("p/", "q")], vec![])),
        (
            base,
            request(
                "dead/write",
                vec![range("dead/", "deep"), empty("dead/", "deep")],
                vec![put("dead/new", "v")],
            ),
        ),
        (
            stale,
            request("stale/range", vec![range("dead/", "deep")], vec![]),
        ),
        (
            stale,
            request("stale/empty", vec![empty("dead/", "deep")], vec![]),
        ),
        (
            base,
            request("delete-live", vec![], vec![delete("live/x", "gone")]),
        ),
        (
            base,
            request("range-after-write", vec![range("dead/", "deep")], vec![]),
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
    assert_eq!(accepted, 1 | 8 | 64);
    assert_eq!(outcomes[0].status, TransactionStatus::Committed);
    assert_eq!(outcomes[1].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[2].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[3].status, TransactionStatus::Committed);
    assert_eq!(outcomes[4].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[5].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[6].status, TransactionStatus::Committed);
    assert_eq!(outcomes[7].conflict, Some(Conflict::Condition { index: 0 }));
    let cut = one_db.pin(None).unwrap();
    let entities = ["live/x", "dead/x", "p/1", "dead/new"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    let dead = one_db
        .point(base, "dead/x", Selector::Latest)
        .unwrap()
        .unwrap();
    assert!(dead.operation.is_deleted());
    assert!(
        one_db
            .point(base, "dead/new", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert!(
        one_db
            .point(cut, "live/x", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .is_deleted()
    );
}

#[test]
fn all_six_guards_pass_and_fail_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let seeds = vec![
        commit_request("seed1", vec![put("a", "a1"), put("b", "b1")]),
        commit_request("seed2", vec![put("dead", "d1")]),
        commit_request("seed3", vec![delete("dead", "gone")]),
    ];
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &seeds);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    let initial = one_db.pin(Some(0)).unwrap();
    let old = one_db.pin(Some(1)).unwrap();
    assert_eq!(base.sequence, 3);
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let all_conditions = || {
        vec![
            unchanged("a"),
            version("a", 1, 0),
            absent("gone"),
            range("m", "n"),
            empty("d", "e"),
            head(),
        ]
    };

    let inputs = vec![
        (base, request("all/pass", all_conditions(), vec![])),
        (
            initial,
            request(
                "fail/unchanged",
                vec![unchanged("a")],
                vec![put("never/1", "x")],
            ),
        ),
        (
            base,
            request(
                "fail/version",
                vec![version("a", 2, 0)],
                vec![put("never/2", "x")],
            ),
        ),
        (
            base,
            request("fail/absent", vec![absent("a")], vec![put("never/3", "x")]),
        ),
        (
            initial,
            request(
                "fail/range",
                vec![range("a", "c")],
                vec![put("never/4", "x")],
            ),
        ),
        (
            base,
            request(
                "fail/empty",
                vec![empty("a", "b")],
                vec![put("never/5", "x")],
            ),
        ),
        (
            old,
            request("fail/head", vec![head()], vec![put("never/6", "x")]),
        ),
        (
            base,
            request(
                "all/write",
                all_conditions(),
                vec![put("new/a", "v"), put("new/b", "v")],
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
    assert_eq!(accepted, 128);
    assert_eq!(outcomes[0].status, TransactionStatus::ReadOnly);
    for (i, outcome) in outcomes.iter().enumerate().take(7).skip(1) {
        assert_eq!(outcome.status, TransactionStatus::Conflict, "{i}");
        assert_eq!(
            outcome.conflict,
            Some(Conflict::Condition { index: 0 }),
            "{i}"
        );
        assert_eq!(outcome.sequence, None);
        assert_eq!(outcome.events, 0);
        assert_eq!(outcome.checked_through, 3);
    }
    assert_eq!(outcomes[7].status, TransactionStatus::Committed);
    assert_eq!(outcomes[7].sequence, Some(4));
    assert_eq!(outcomes[7].checked_through, 3);
    assert_eq!(outcomes[7].events, 2);
    let cut = one_db.pin(None).unwrap();
    let entities = ["a", "b", "dead", "gone", "new/a", "new/b"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    for i in 1..=6 {
        assert!(
            one_db
                .point(cut, &format!("never/{i}"), Selector::Latest)
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn stale_bases_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let seeds = vec![
        commit_request("seed1", vec![put("a", "v1"), put("b", "v1")]),
        commit_request("seed2", vec![put("a", "v2"), put("c", "v1")]),
        commit_request("seed3", vec![delete("b", "gone")]),
    ];
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &seeds);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let old = one_db.pin(Some(1)).unwrap();
    assert_eq!(one_db.pin(None).unwrap().sequence, 3);
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let inputs = vec![
        (
            old,
            request("stale/unchanged", vec![unchanged("a")], vec![]),
        ),
        (
            old,
            request("stale/version", vec![version("a", 2, 0)], vec![]),
        ),
        (old, request("stale/absent", vec![absent("c")], vec![])),
        (old, request("stale/range", vec![range("a", "z")], vec![])),
        (old, request("stale/empty", vec![empty("b", "c")], vec![])),
        (old, request("stale/head", vec![head()], vec![])),
        (old, request("stale/write-new", vec![], vec![put("d", "v")])),
        (
            old,
            request("stale/write-old", vec![], vec![put("a", "v3")]),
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
    assert_eq!(accepted, 64);
    for (i, outcome) in outcomes.iter().enumerate().take(6) {
        assert_eq!(outcome.status, TransactionStatus::Conflict, "{i}");
        assert_eq!(
            outcome.conflict,
            Some(Conflict::Condition { index: 0 }),
            "{i}"
        );
        assert_eq!(outcome.checked_through, 3);
    }
    assert_eq!(outcomes[6].status, TransactionStatus::Committed);
    assert_eq!(outcomes[6].sequence, Some(4));
    assert_eq!(outcomes[6].checked_through, 3);
    assert_eq!(outcomes[7].status, TransactionStatus::Conflict);
    assert_eq!(outcomes[7].conflict, Some(Conflict::Write { index: 0 }));
    assert_eq!(outcomes[7].checked_through, 4);
    assert_eq!(outcomes[7].base, Some(1));
    let cut = one_db.pin(None).unwrap();
    let entities = ["a", "b", "c", "d"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    let a = one_db.point(cut, "a", Selector::Latest).unwrap().unwrap();
    assert_eq!(a.operation.payload(), Some("v2"));
    assert_eq!(
        one_db
            .point(cut, "d", Selector::Latest)
            .unwrap()
            .unwrap()
            .id,
        VersionId {
            transaction: 4,
            ordinal: 0
        }
    );
}
