use crate::{Conflict, Error, PageLimits, Selector, TransactionStatus};

use super::super::Resolvers;
use super::support::{
    absent, commit_request, compare_pools, copy_roots, create, open, put, request, seeded_copies,
};

#[test]
fn groups_of_one_to_eight_publish_in_input_order_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = commit_request("seed", vec![put("seed", "s")]);
    let [one_root, four_root, scalar_root] = seeded_copies(&tmp, &[seed]);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let mut serial = 0u64;
    for size in 1..=8usize {
        let base = one_db.pin(None).unwrap();
        assert_eq!(four_db.pin(None).unwrap(), base);
        assert_eq!(scalar_db.pin(None).unwrap(), base);
        let mut inputs = Vec::with_capacity(size);
        for i in 0..size {
            let entity = format!("order/{serial:05}");
            serial += 1;
            inputs.push((
                base,
                request(
                    &format!("size/{size}/{i}"),
                    vec![absent(&entity)],
                    vec![put(&entity, "v")],
                ),
            ));
        }
        let expected_mask = if size == 8 {
            255
        } else {
            ((1u16 << size) - 1) as u8
        };
        let (outcomes, accepted) = compare_pools(
            &one,
            &four,
            &mut one_db,
            &mut four_db,
            &mut scalar_db,
            &inputs,
        );
        assert_eq!(accepted, expected_mask, "size {size}");
        assert_eq!(outcomes.len(), size);
        for (i, outcome) in outcomes.iter().enumerate() {
            assert_eq!(outcome.request_id, format!("size/{size}/{i}"));
            assert_eq!(outcome.status, TransactionStatus::Committed);
            assert_eq!(outcome.base, Some(base.sequence));
            assert_eq!(outcome.checked_through, base.sequence + i as u64);
            assert_eq!(outcome.sequence, Some(base.sequence + i as u64 + 1));
            assert_eq!(outcome.events, 1);
        }
    }
    let cut = one_db.pin(None).unwrap();
    assert_eq!(cut.sequence, 1 + 36);
    super::support::assert_same_state(&one_db, &scalar_db, cut, &[]);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &[]);

    let before = one_db.info().unwrap();
    assert!(matches!(
        one.transact(&mut one_db, vec![]),
        Err(Error::Limit(_))
    ));
    let base = one_db.pin(None).unwrap();
    let nine: Vec<_> = (0..9)
        .map(|i| {
            (
                base,
                request(
                    &format!("nine/{i}"),
                    vec![],
                    vec![put(&format!("nine/{i}"), "v")],
                ),
            )
        })
        .collect();
    assert!(matches!(
        one.transact(&mut one_db, nine.clone()),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        four.transact(&mut four_db, nine),
        Err(Error::Limit(_))
    ));
    assert_eq!(one_db.info().unwrap(), before);
    assert_eq!(four_db.info().unwrap(), before);
}

#[test]
fn same_group_retries_and_existing_replays_match_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let base_root = tmp.path().join("base");
    let mut seed_db = create(&base_root);
    seed_db
        .commit(&commit_request("seed", vec![put("seed", "s")]))
        .unwrap();
    let prior_base = seed_db.pin(None).unwrap();
    let prior_request = request(
        "prior/write",
        vec![absent("prior")],
        vec![put("prior", "v")],
    );
    let prior_outcome = seed_db.transact(prior_base, &prior_request).unwrap();
    assert_eq!(prior_outcome.status, TransactionStatus::Committed);
    assert_eq!(prior_outcome.sequence, Some(2));
    drop(seed_db);
    let [one_root, four_root, scalar_root] = copy_roots(&tmp, &base_root);
    let mut one_db = open(&one_root);
    let mut four_db = open(&four_root);
    let mut scalar_db = open(&scalar_root);
    let base = one_db.pin(None).unwrap();
    assert_eq!(base.sequence, 2);
    let one = Resolvers::new(false).unwrap();
    let four = Resolvers::new(true).unwrap();
    let write = request("g/w", vec![absent("newkey")], vec![put("newkey", "v")]);
    let read = request("g/read", vec![absent("missing")], vec![]);
    let conflict = request("g/c", vec![absent("seed")], vec![]);
    let inputs = vec![
        (base, write.clone()),
        (base, write.clone()),
        (base, read.clone()),
        (base, read.clone()),
        (base, conflict.clone()),
        (base, conflict.clone()),
        (prior_base, prior_request.clone()),
        (prior_base, prior_request.clone()),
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
    assert_eq!(outcomes[0], outcomes[1]);
    assert_eq!(outcomes[2], outcomes[3]);
    assert_eq!(outcomes[4], outcomes[5]);
    assert_eq!(outcomes[6], prior_outcome);
    assert_eq!(outcomes[7], prior_outcome);
    assert_eq!(outcomes[0].status, TransactionStatus::Committed);
    assert_eq!(outcomes[0].sequence, Some(3));
    assert_eq!(outcomes[0].checked_through, 2);
    assert_eq!(outcomes[2].status, TransactionStatus::ReadOnly);
    assert_eq!(outcomes[2].checked_through, 3);
    assert_eq!(outcomes[4].status, TransactionStatus::Conflict);
    assert_eq!(outcomes[4].conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(outcomes[4].checked_through, 3);
    let cut = one_db.pin(None).unwrap();
    let entities = ["seed", "prior", "newkey", "missing"];
    super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
    super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);

    let before = one_db.info().unwrap();
    let (replayed, accepted) = compare_pools(
        &one,
        &four,
        &mut one_db,
        &mut four_db,
        &mut scalar_db,
        &inputs,
    );
    assert_eq!(accepted, 0);
    assert_eq!(replayed, outcomes);
    assert_eq!(one_db.info().unwrap(), before);
    assert_eq!(four_db.info().unwrap(), before);
}

#[test]
fn reordering_inputs_changes_winner_and_parallel_publication_is_input_order() {
    let seed = commit_request("seed", vec![put("seed", "s")]);
    let first = request(
        "order/a",
        vec![absent("order/key")],
        vec![put("order/key", "a")],
    );
    let second = request(
        "order/b",
        vec![absent("order/key")],
        vec![put("order/key", "b")],
    );
    for (label, order, winner, loser, payload) in [
        ("forward", [&first, &second], "order/a", "order/b", "a"),
        ("reverse", [&second, &first], "order/b", "order/a", "b"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let [one_root, four_root, scalar_root] = seeded_copies(&tmp, std::slice::from_ref(&seed));
        let mut one_db = open(&one_root);
        let mut four_db = open(&four_root);
        let mut scalar_db = open(&scalar_root);
        let base = one_db.pin(None).unwrap();
        let one = Resolvers::new(false).unwrap();
        let four = Resolvers::new(true).unwrap();
        let inputs = vec![(base, order[0].clone()), (base, order[1].clone())];
        let (outcomes, accepted) = compare_pools(
            &one,
            &four,
            &mut one_db,
            &mut four_db,
            &mut scalar_db,
            &inputs,
        );
        assert_eq!(accepted, 1, "{label}");
        assert_eq!(outcomes[0].request_id, winner, "{label}");
        assert_eq!(outcomes[0].status, TransactionStatus::Committed);
        assert_eq!(outcomes[1].request_id, loser, "{label}");
        assert_eq!(outcomes[1].status, TransactionStatus::Conflict);
        assert_eq!(outcomes[1].conflict, Some(Conflict::Condition { index: 0 }));
        let cut = one_db.pin(None).unwrap();
        assert_eq!(
            one_db
                .point(cut, "order/key", Selector::Latest)
                .unwrap()
                .unwrap()
                .operation
                .payload(),
            Some(payload),
            "{label}"
        );
        let entities = ["seed", "order/key"];
        super::support::assert_same_state(&one_db, &scalar_db, cut, &entities);
        super::support::assert_same_state(&four_db, &scalar_db, cut, &entities);
    }

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("parallel-order");
    let mut db = create(&root);
    db.commit(&commit_request("seed", vec![put("seed", "s")]))
        .unwrap();
    let pool = Resolvers::new(true).unwrap();
    for group in 0..8u64 {
        let base = db.pin(None).unwrap();
        let inputs: Vec<_> = (0..8u64)
            .map(|i| {
                let n = group * 8 + i;
                let entity = format!("order/seq/{n:04}");
                (
                    base,
                    request(
                        &format!("order/g{group}/{i}"),
                        vec![absent(&entity)],
                        vec![put(&entity, "v")],
                    ),
                )
            })
            .collect();
        let done = pool.transact(&mut db, inputs).unwrap();
        assert_eq!(done.accepted, 255);
        assert_eq!(done.outcomes.len(), 8);
        for (i, outcome) in done.outcomes.iter().enumerate() {
            assert_eq!(outcome.request_id, format!("order/g{group}/{i}"));
            assert_eq!(outcome.status, TransactionStatus::Committed);
            assert_eq!(outcome.sequence, Some(base.sequence + i as u64 + 1));
            assert_eq!(outcome.checked_through, base.sequence + i as u64);
        }
        let cut = db.pin(None).unwrap();
        let feed = db
            .feed(
                cut,
                base.sequence,
                PageLimits {
                    rows: 8,
                    ..PageLimits::default()
                },
            )
            .unwrap();
        assert_eq!(feed.items.len(), 8);
        for (i, tx) in feed.items.iter().enumerate() {
            assert_eq!(tx.request_id, format!("order/g{group}/{i}"));
        }
    }
}
