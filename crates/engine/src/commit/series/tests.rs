use crate::{
    CommitRequest, Cut, Error, Mutation, Operation, Page, PageLimits, RecoveryMode, Selector,
    Store, StoreId, Version,
};

mod crash;
mod support;

fn payload(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("expected live content"),
    }
}

fn assert_page_eq<T: PartialEq + std::fmt::Debug, C: PartialEq + std::fmt::Debug>(
    left: Page<T, C>,
    right: Page<T, C>,
) {
    assert_eq!(left.cut, right.cut);
    assert_eq!(left.items, right.items);
    assert_eq!(left.next, right.next);
    assert_eq!(left.examined, right.examined);
    assert_eq!(left.decoded_bytes, right.decoded_bytes);
}

/// Every read shape must agree with the store that published the same requests
/// one scalar commit at a time.
fn assert_view_eq(left: &Store, right: &Store, cut: Cut) {
    for entity in ["base", "alpha", "tie", "beta"] {
        for selector in [
            Selector::Latest,
            Selector::Oldest,
            Selector::EventTime(7),
            Selector::EventTime(10),
            Selector::EventTime(40),
        ] {
            assert_eq!(
                left.point(cut, entity, selector).unwrap(),
                right.point(cut, entity, selector).unwrap(),
                "{entity} / {selector:?}"
            );
        }
        assert_page_eq(
            left.history(cut, entity, 0, PageLimits::default()).unwrap(),
            right
                .history(cut, entity, 0, PageLimits::default())
                .unwrap(),
        );
    }
    for after in 0..=cut.sequence {
        assert_page_eq(
            left.feed(cut, after, PageLimits::default()).unwrap(),
            right.feed(cut, after, PageLimits::default()).unwrap(),
        );
    }
    assert_page_eq(
        left.range(cut, None, PageLimits::default()).unwrap(),
        right.range(cut, None, PageLimits::default()).unwrap(),
    );
}

fn publish_scalar(store: &mut Store, requests: &[CommitRequest]) -> Vec<crate::Receipt> {
    requests
        .iter()
        .map(|request| store.commit(request).expect("scalar reference commit"))
        .collect()
}

#[test]
fn grouped_series_is_exactly_the_scalar_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let (series_root, scalar_root) = support::seeded_pair(&tmp);
    let mut series = support::open(&series_root);
    let mut scalar = support::open(&scalar_root);
    let requests = support::series_requests();
    let base = series.pin(None).unwrap();

    let mut calls = vec![];
    let cost = series
        .publish_series(base, &requests, true, |index| {
            calls.push(index);
            Ok(())
        })
        .unwrap();
    assert_eq!(calls, vec![requests.len() - 1]);
    assert_eq!(
        cost,
        crate::commit::SeriesCost {
            commits: 1,
            commit_us: cost.commit_us
        }
    );
    assert!(
        cost.commit_us > 0,
        "a durable redb commit must report its time"
    );

    let receipts = publish_scalar(&mut scalar, &requests);
    assert_eq!(support::tables(&series), support::tables(&scalar));
    let head = series.info().unwrap();
    for (request, expected) in requests.iter().zip(&receipts) {
        let retried = series.commit(request).unwrap();
        assert_eq!(retried, *expected);
    }
    assert_eq!(
        series.info().unwrap(),
        head,
        "retry must not enter the writer"
    );

    let cut = series.pin(None).unwrap();
    assert_eq!(cut.sequence, base.sequence + requests.len() as u64);
    assert_view_eq(&series, &scalar, cut);
    let alpha = series
        .point(cut, "alpha", Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(payload(&alpha), "a3");
    let tie = series
        .point(cut, "tie", Selector::EventTime(7))
        .unwrap()
        .unwrap();
    assert_eq!(payload(&tie), "t2");

    drop(series);
    drop(scalar);
    let series = support::open(&series_root);
    let scalar = support::open(&scalar_root);
    let cut = series.pin(None).unwrap();
    assert_view_eq(&series, &scalar, cut);
    let old = series.pin(Some(base.sequence + 1)).unwrap();
    let tie = series
        .point(old, "tie", Selector::EventTime(7))
        .unwrap()
        .unwrap();
    assert_eq!(payload(&tie), "t1");
}

#[test]
fn ungrouped_series_commits_each_position_and_matches_scalar() {
    let tmp = tempfile::tempdir().unwrap();
    let (series_root, scalar_root) = support::seeded_pair(&tmp);
    let mut series = support::open(&series_root);
    let mut scalar = support::open(&scalar_root);
    let requests = support::series_requests();
    let base = series.pin(None).unwrap();

    let mut calls = vec![];
    let cost = series
        .publish_series(base, &requests, false, |index| {
            calls.push(index);
            Ok(())
        })
        .unwrap();
    assert_eq!(calls, (0..requests.len()).collect::<Vec<_>>());
    assert_eq!(cost.commits, requests.len() as u64);
    assert!(cost.commit_us > 0);

    let receipts = publish_scalar(&mut scalar, &requests);
    assert_eq!(support::tables(&series), support::tables(&scalar));
    for (request, expected) in requests.iter().zip(&receipts) {
        assert_eq!(series.commit(request).unwrap(), *expected);
    }
    assert_view_eq(&series, &scalar, series.pin(None).unwrap());

    drop(series);
    drop(scalar);
    let series = support::open(&series_root);
    let scalar = support::open(&scalar_root);
    assert_view_eq(&series, &scalar, series.pin(None).unwrap());
}

#[test]
fn series_length_is_bounded_to_eight_positions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("store"));
    let base = store.pin(None).unwrap();
    assert!(matches!(
        store.publish_series(base, &[], true, |_| Ok(())),
        Err(Error::Limit(_))
    ));
    let nine: Vec<_> = (0..9)
        .map(|index| {
            support::request(
                &format!("position-{index}"),
                vec![support::put(&format!("entity-{index}"), None, "v")],
            )
        })
        .collect();
    assert!(matches!(
        store.publish_series(base, &nine, true, |_| Ok(())),
        Err(Error::Limit(_))
    ));
    assert_eq!(store.info().unwrap().head, 0, "refusals must stage nothing");

    let cost = store
        .publish_series(base, &nine[..8], true, |_| Ok(()))
        .unwrap();
    assert_eq!(cost.commits, 1);
    assert_eq!(store.info().unwrap().head, 8);
}

#[test]
fn fresh_only_series_refuses_duplicate_and_existing_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("duplicates"));
    let base = store.pin(None).unwrap();
    let repeated = vec![
        support::request("dup", vec![support::put("a", None, "1")]),
        support::request("dup", vec![support::put("b", None, "2")]),
    ];
    assert!(matches!(
        store.publish_series(base, &repeated, true, |_| Ok(())),
        Err(Error::Invalid("series repeats a request ID"))
    ));
    assert_eq!(store.info().unwrap().head, 0);
    assert!(store.point(base, "a", Selector::Latest).unwrap().is_none());

    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("existing"));
    let original = support::request("known", vec![support::put("a", None, "1")]);
    store.commit(&original).unwrap();
    let base = store.pin(None).unwrap();
    let requests = vec![
        original,
        support::request("fresh", vec![support::put("b", None, "2")]),
    ];
    assert!(matches!(
        store.publish_series(base, &requests, true, |_| Ok(())),
        Err(Error::Invalid(
            "series requires request IDs that are not yet published"
        ))
    ));
    assert_eq!(store.info().unwrap().head, 1);
}

#[test]
fn fresh_only_series_refuses_stale_and_foreign_bases() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("store"));
    store
        .commit(&support::request(
            "seed",
            vec![support::put("seed", None, "v")],
        ))
        .unwrap();
    let head = store.pin(None).unwrap();
    let stale = store.pin(Some(0)).unwrap();
    let requests = vec![support::request(
        "fresh",
        vec![support::put("a", None, "1")],
    )];
    assert!(matches!(
        store.publish_series(stale, &requests, true, |_| Ok(())),
        Err(Error::Invalid("series base must be the current store head"))
    ));
    let future = Cut {
        sequence: head.sequence + 1,
        ..head
    };
    assert!(matches!(
        store.publish_series(future, &requests, true, |_| Ok(())),
        Err(Error::Invalid("series base must be the current store head"))
    ));
    let foreign = Cut {
        store_id: StoreId([0x5a; 16]),
        sequence: head.sequence,
    };
    assert!(matches!(
        store.publish_series(foreign, &requests, true, |_| Ok(())),
        Err(Error::Invalid("series base must be the current store head"))
    ));
    assert_eq!(store.info().unwrap().head, head.sequence);
    assert!(store.point(head, "a", Selector::Latest).unwrap().is_none());
}

#[test]
fn invalid_request_shapes_are_refused_before_any_staging() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("store"));
    let base = store.pin(None).unwrap();
    let cases = [
        vec![support::request("empty", vec![])],
        vec![support::request(
            "duplicate-entity",
            vec![support::put("a", None, "1"), support::put("a", None, "2")],
        )],
        vec![support::request(
            &"x".repeat(crate::MAX_ID_BYTES + 1),
            vec![support::put("a", None, "1")],
        )],
    ];
    for requests in cases {
        assert!(
            store
                .publish_series(base, &requests, true, |_| Ok(()))
                .is_err()
        );
        assert_eq!(store.info().unwrap().head, 0);
    }
    assert!(store.info().is_ok(), "refusals must not poison the store");
}

#[test]
fn a_rejected_group_aborts_positions_already_staged() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("store"));
    let base = store.pin(None).unwrap();
    let requests = vec![
        support::request("first", vec![support::put("live", None, "v1")]),
        support::request("second", vec![support::restore("live", None, "v2")]),
    ];
    let before = store.info().unwrap();
    assert!(matches!(
        store.publish_series(base, &requests, true, |_| Ok(())),
        Err(Error::Invalid(
            "restore requires a currently deleted entity"
        ))
    ));
    assert_eq!(store.info().unwrap(), before);
    assert!(
        store
            .point(base, "live", Selector::Latest)
            .unwrap()
            .is_none()
    );

    let receipt = store.commit(&requests[0]).unwrap();
    assert_eq!(receipt.sequence, 1, "first request ID was not published");
}

#[test]
fn callback_failure_interrupts_group_and_leaves_a_scalar_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let mut grouped = support::create(&tmp.path().join("grouped"));
    let base = grouped.pin(None).unwrap();
    let requests = support::series_requests();
    assert!(matches!(
        grouped.publish_series(base, &requests, true, |_| Err(Error::Invalid(
            "join failed"
        ))),
        Err(Error::Invalid("join failed"))
    ));
    assert_eq!(grouped.info().unwrap().head, 0);
    assert!(
        grouped
            .point(base, "alpha", Selector::Latest)
            .unwrap()
            .is_none()
    );

    let mut serial = support::create(&tmp.path().join("serial"));
    let base = serial.pin(None).unwrap();
    let mut calls = vec![];
    assert!(matches!(
        serial.publish_series(base, &requests, false, |index| {
            calls.push(index);
            if index == 1 {
                Err(Error::Invalid("join failed"))
            } else {
                Ok(())
            }
        }),
        Err(Error::Invalid("join failed"))
    ));
    assert_eq!(calls, vec![0, 1]);
    let cut = serial.pin(None).unwrap();
    assert_eq!(cut.sequence, 1, "only the first position is durable");
    assert_eq!(
        payload(
            &serial
                .point(cut, "alpha", Selector::Latest)
                .unwrap()
                .unwrap()
        ),
        "a1"
    );
    assert!(
        serial
            .point(cut, "beta", Selector::Latest)
            .unwrap()
            .is_none()
    );
    assert_eq!(serial.commit(&requests[0]).unwrap().sequence, 1);
    assert_eq!(serial.commit(&requests[1]).unwrap().sequence, 2);
}

#[test]
fn series_publication_rejects_a_two_unit_store() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = crate::two_unit::create(
        tmp.path().join("store"),
        support::options(),
        RecoveryMode::Scan,
    )
    .unwrap();
    let base = store.pin(None).unwrap();
    let requests = vec![support::request(
        "fresh",
        vec![support::put("a", None, "1")],
    )];
    assert!(matches!(
        store.publish_series(base, &requests, true, |_| Ok(())),
        Err(Error::Unsupported(
            "series publication requires a one-file store"
        ))
    ));
    assert_eq!(store.info().unwrap().head, 0);
}

#[test]
fn series_position_mutation_length_still_uses_the_scalar_limit() {
    // A position is a normal commit request; the series bound does not admit
    // shapes that a scalar commit would refuse.
    let tmp = tempfile::tempdir().unwrap();
    let mut store = support::create(&tmp.path().join("store"));
    let base = store.pin(None).unwrap();
    let request = support::request(
        "too-many",
        (0..crate::MAX_MUTATIONS + 1)
            .map(|index| support::put(&format!("entity-{index}"), None, "v"))
            .collect::<Vec<Mutation>>(),
    );
    assert!(matches!(
        store.publish_series(base, &[request], true, |_| Ok(())),
        Err(Error::Invalid("batch must contain 1..=256 mutations"))
    ));
}
