//! Historical pins, event ties, session read sets and restart.

use crate::support::*;

#[test]
fn historical_pins_and_event_ties_hold_for_grouped_acknowledgements() {
    let server = Running::start(Grouping::Bounded(4));
    let mut writer = server.client();
    let mut reader = server.client();
    let entries = [("alpha", 10), ("bravo", 20), ("charlie", 20)];
    for (round, (word, time)) in entries.iter().enumerate() {
        let receipt = writer
            .commit(&request(&format!("h{round}"), "k", word, *time))
            .unwrap();
        assert_eq!(receipt.sequence, round as u64 + 1);
    }
    let head = reader.pin("main", None).unwrap();
    assert_eq!(head.sequence, 3);
    for (sequence, word) in [(1, "alpha"), (2, "bravo"), (3, "charlie")] {
        let cut = reader.pin("main", Some(sequence)).unwrap();
        assert_eq!(
            point_value(&mut reader, &cut, "k", Selector::Latest).as_deref(),
            Some(word)
        );
    }
    let empty = reader.pin("main", Some(0)).unwrap();
    assert_eq!(
        point_value(&mut reader, &empty, "k", Selector::Latest),
        None
    );
    assert_eq!(
        point_value(&mut reader, &empty, "k", Selector::EventTime(9)),
        None
    );
    assert_eq!(
        point_value(&mut reader, &head, "k", Selector::EventTime(20)).as_deref(),
        Some("charlie"),
        "a tie resolves to the later published position"
    );
    let second = reader.pin("main", Some(2)).unwrap();
    assert_eq!(
        point_value(&mut reader, &second, "k", Selector::EventTime(20)).as_deref(),
        Some("bravo")
    );
    let first = reader.pin("main", Some(1)).unwrap();
    assert_eq!(
        point_value(&mut reader, &first, "k", Selector::EventTime(20)).as_deref(),
        Some("alpha")
    );
    assert_eq!(
        point_value(&mut reader, &head, "k", Selector::EventTime(10)).as_deref(),
        Some("alpha")
    );
    assert_eq!(
        point_value(&mut reader, &head, "k", Selector::EventTime(21)).as_deref(),
        Some("charlie")
    );
    let history = reader
        .history(&head, "k", 0, PageLimits::default())
        .unwrap();
    let ids: Vec<u64> = history
        .items
        .iter()
        .map(|v| v.version.id.transaction)
        .collect();
    assert_eq!(ids, [1, 2, 3]);
    assert_eq!(
        history.items[2].version.operation.payload(),
        Some("charlie")
    );

    let mut session = writer.begin_transaction("snapshot").unwrap();
    assert_eq!(session.base().sequence, 3);
    assert_eq!(
        session
            .point("k", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("charlie")
    );
    let mut other = server.client();
    other.commit(&request("h3", "k", "delta", 30)).unwrap();
    assert_eq!(
        session
            .point("k", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("charlie"),
        "a session read set stays at its base"
    );
    session.abort().unwrap();
    let latest = reader.pin("main", None).unwrap();
    assert_eq!(
        point_value(&mut reader, &latest, "k", Selector::Latest).as_deref(),
        Some("delta")
    );
    assert_eq!(
        point_value(&mut reader, &head, "k", Selector::Latest).as_deref(),
        Some("charlie")
    );
}

#[test]
fn a_restarted_server_counts_only_what_it_saw() {
    let mut server = Running::start(Grouping::Bounded(5));
    let mut client = server.client();
    let first = client.commit(&request("before", "k", "alpha", 10)).unwrap();
    let second = client.commit(&request("again", "k", "bravo", 20)).unwrap();
    assert_eq!((first.sequence, second.sequence), (1, 2));
    assert_eq!(client.commit_stats().unwrap().positions, 2);
    let dir = server.stop();

    let server = Running::resume(dir, Grouping::Bounded(2));
    let mut client = server.client();
    let stats = client.commit_stats().unwrap();
    assert_eq!(stats.group_size, 2);
    assert_idle(&stats);
    let cut = client.pin("main", None).unwrap();
    assert_eq!(cut.sequence, 2);
    let items = feed(&mut client, &cut);
    assert_eq!(
        items
            .iter()
            .map(|item| item.request_id.as_str())
            .collect::<Vec<_>>(),
        ["before", "again"]
    );
    assert_eq!(
        point_value(&mut client, &cut, "k", Selector::Latest).as_deref(),
        Some("bravo")
    );
    let replay = client.commit(&request("before", "k", "alpha", 10)).unwrap();
    assert_eq!(replay, first);
    let stats = client.commit_stats().unwrap();
    assert_eq!(stats.positions, 0);
    assert_eq!(stats.durable_commits, 0);
    assert_eq!(stats.replays, 1);
    assert!(stats.requests >= 1);
    assert_eq!(client.pin("main", None).unwrap().sequence, 2);
}
