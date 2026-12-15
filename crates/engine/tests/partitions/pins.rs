//! Pins, exact versions, feeds and recorded-change ranges across sealed ranges.

use crate::support::*;

fn range_page(client: &mut Client, cut: &BranchCut, query: RangeQuery) -> Vec<BranchVersion> {
    client
        .range(cut, &query, None, PageLimits::default())
        .unwrap()
        .items
}

#[test]
fn pins_captured_before_movement_keep_exact_answers() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let mut server = Running::created_partitioned(
        &socket,
        &root,
        4,
        MaintenanceOptions::default(),
        PartitionOptions {
            rows: 4,
            hot_rows: 4,
            interval_ms: 1,
        },
    );
    let mut client = server.client();
    for i in 0..4 {
        commit(&mut client, i);
    }
    // Four hot frames are below the eight-position threshold.
    let before = client.partitions().unwrap();
    assert_eq!((before.info.through, before.info.partitions), (0, 0));
    assert!(!before.pending);
    let early = client.pin("main", None).unwrap();
    let early_audit = client.audit(&early, 0, PageLimits::default()).unwrap();
    assert_eq!((early_audit.transactions, early_audit.events), (4, 4));
    assert_eq!(
        early_audit.logical_payload_bytes,
        (0..4).map(|i| payload(i).len() as u64).sum::<u64>()
    );

    for i in 4..20 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 16, WAIT);
    assert_eq!(settled.info.head, 20);
    assert_eq!(settled.info.hot_rows, 4);
    assert_eq!(settled.info.partitions, 4);
    assert_eq!(settled.batches, 4);
    let mid = client.pin("main", Some(8)).unwrap();
    let head = client.pin("main", None).unwrap();
    assert_eq!((early.sequence, mid.sequence, head.sequence), (4, 8, 20));
    for cut in [&early, &mid, &head] {
        assert_eq!(cut.store_id, client.store_id());
        assert_eq!(cut.branch, "main");
    }

    // The pin predates movement of all four frames.
    assert_latest(&mut client, &early, 4);
    let first = point(
        &mut client,
        &early,
        &entity(1),
        Selector::Exact(VersionId {
            transaction: 2,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(first.version.operation.payload(), Some(payload(1).as_str()));
    let history = client
        .history(&early, &entity(0), 0, PageLimits::default())
        .unwrap();
    assert_eq!(history.items.len(), 1);
    assert_eq!(history.items[0].version.id.transaction, 1);
    let feed = client.feed(&early, 0, PageLimits::default()).unwrap();
    assert_eq!(feed.items.len(), 4);
    for (i, item) in feed.items.iter().enumerate() {
        assert_eq!(item.sequence, i as u64 + 1);
        assert_eq!(item.request_id, format!("w{i}"));
        assert_eq!(item.events.len(), 1);
        assert_eq!(
            item.events[0].version.operation.payload(),
            Some(payload(i).as_str())
        );
    }
    let latest_page = range_page(
        &mut client,
        &early,
        RangeQuery {
            prefix: Some("doc/".into()),
            ..Default::default()
        },
    );
    assert_eq!(latest_page.len(), 4);
    for item in latest_page {
        let e: usize = item
            .version
            .entity
            .trim_start_matches("doc/")
            .parse()
            .unwrap();
        let (transaction, body) = latest(4, e).unwrap();
        assert_eq!(item.version.id.transaction, transaction);
        assert_eq!(item.version.operation.payload(), Some(body.as_str()));
    }

    // These frames are on the sealed side of the new cut.
    let feed = client.feed(&mid, 0, PageLimits::default()).unwrap();
    assert_eq!(feed.items.len(), 8);
    assert_eq!(
        feed.items
            .iter()
            .map(|item| item.sequence)
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    assert_latest(&mut client, &mid, 8);
    let eighth = point(
        &mut client,
        &mid,
        &entity(7),
        Selector::Exact(VersionId {
            transaction: 8,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(
        eighth.version.operation.payload(),
        Some(payload(7).as_str())
    );

    // The head mixes sealed and hot frames.
    assert_latest(&mut client, &head, 20);
    let history = client
        .history(&head, &entity(0), 0, PageLimits::default())
        .unwrap();
    assert_eq!(
        history
            .items
            .iter()
            .map(|item| item.version.id.transaction)
            .collect::<Vec<_>>(),
        [1, 11]
    );
    let last = point(
        &mut client,
        &head,
        &entity(9),
        Selector::Exact(VersionId {
            transaction: 20,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(last.version.operation.payload(), Some(payload(19).as_str()));

    let changes = range_page(
        &mut client,
        &head,
        RangeQuery {
            prefix: Some("doc/".into()),
            selector: RangeSelector::RecordedChanges { start: 13, end: 20 },
            ..Default::default()
        },
    );
    let mut positions: Vec<u64> = changes
        .iter()
        .map(|item| item.version.id.transaction)
        .collect();
    positions.sort_unstable();
    assert_eq!(positions, (13..20).collect::<Vec<_>>());
    let effective = point(&mut client, &head, &entity(9), Selector::EventTime(14)).unwrap();
    assert_eq!(effective.version.id.transaction, 10);
    assert_eq!(
        effective.version.operation.payload(),
        Some(payload(9).as_str())
    );

    let query = RangeQuery {
        prefix: Some("doc/".into()),
        ..Default::default()
    };
    let first_page = client
        .range(
            &head,
            &query,
            None,
            PageLimits {
                rows: 3,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(first_page.items.len(), 3);
    let cursor = first_page.next.clone().expect("a continued range");
    let mut seen: Vec<(String, u64)> = first_page
        .items
        .iter()
        .map(|item| (item.version.entity.clone(), item.version.id.transaction))
        .collect();
    for i in 20..24 {
        commit(&mut client, i);
    }
    let moved = wait_settled(&mut client, 20, WAIT);
    assert_eq!((moved.info.head, moved.info.hot_rows), (24, 4));
    assert_eq!(moved.batches, 5);
    let rest = client
        .range(&head, &query, Some(&cursor), PageLimits::default())
        .unwrap();
    assert_eq!(rest.next, None);
    seen.extend(
        rest.items
            .iter()
            .map(|item| (item.version.entity.clone(), item.version.id.transaction)),
    );
    seen.sort();
    let mut expected: Vec<(String, u64)> = (0..ENTITIES)
        .map(|e| (entity(e), latest(20, e).unwrap().0))
        .collect();
    expected.sort();
    assert_eq!(seen, expected);
    let repeated = client.audit(&early, 0, PageLimits::default()).unwrap();
    assert_eq!(
        (
            repeated.transactions,
            repeated.events,
            repeated.logical_payload_bytes,
        ),
        (
            early_audit.transactions,
            early_audit.events,
            early_audit.logical_payload_bytes,
        )
    );
    let head_audit = client.audit(&head, 0, PageLimits::default()).unwrap();
    assert_eq!((head_audit.transactions, head_audit.events), (20, 20));
    assert_eq!(
        head_audit.logical_payload_bytes,
        (0..20).map(|i| payload(i).len() as u64).sum::<u64>()
    );
    server.stop();
}
