//! Overlapping clients, retries and same-ID intents.

use crate::support::*;

#[test]
fn overlapping_clients_agree_on_ack_order_feed_and_index() {
    for size in [1, 4, 8] {
        let server = Running::start(Grouping::Bounded(size));
        let receipts: Vec<(Receipt, String, &'static str)> = thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|worker| {
                    let mut client = server.client();
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        let mut last = 0;
                        for round in 0..3 {
                            let index = worker * 3 + round;
                            let id = format!("w{worker}-{round}");
                            let receipt = client
                                .commit(&request(
                                    &id,
                                    &format!("key/{index}"),
                                    WORDS[index],
                                    index as i64 + 1,
                                ))
                                .unwrap();
                            assert!(receipt.sequence > last, "one connection acks in order");
                            last = receipt.sequence;
                            local.push((receipt, id, WORDS[index]));
                        }
                        local
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| handle.join().unwrap())
                .collect()
        });
        assert_eq!(receipts.len(), 12);
        let mut by_sequence = BTreeMap::new();
        let mut by_word = BTreeMap::new();
        for (receipt, id, word) in &receipts {
            assert!(
                by_sequence
                    .insert(receipt.sequence, (id.as_str(), *word))
                    .is_none()
            );
            assert!(by_word.insert(*word, receipt.sequence).is_none());
        }
        assert_eq!(
            by_sequence.keys().copied().collect::<Vec<_>>(),
            (1..=12).collect::<Vec<_>>()
        );
        let mut reader = server.client();
        let cut = reader.pin("main", None).unwrap();
        assert_eq!(cut.sequence, 12);
        assert_eq!(reader.info().unwrap().head, 12);
        assert_eq!(reader.info().unwrap().events, 12);
        let items = feed(&mut reader, &cut);
        assert_eq!(items.len(), 12);
        for item in &items {
            let (id, word) = by_sequence[&item.sequence];
            assert_eq!(item.origin, "main");
            assert_eq!(item.request_id, id);
            assert_eq!(item.events.len(), 1);
            assert_eq!(item.events[0].version.operation.payload(), Some(word));
        }
        let options = SearchOptions {
            selector: SearchSelector::All,
            ..Default::default()
        };
        let hits = reader.search(&cut, "hotel", &options).unwrap();
        assert_eq!(hits.path, SearchPath::Index);
        assert_eq!(hits.total_hits, 1);
        assert_eq!(
            hits.items[0].version.version.id.transaction,
            by_word["hotel"]
        );
        let stats = reader.commit_stats().unwrap();
        assert_eq!(stats.group_size, size);
        assert_eq!(stats.requests, 12);
        assert_eq!(stats.positions, 12);
        assert_eq!(stats.replays, 0);
        assert_eq!(stats.rejected, 0);
        assert!((1..=size).contains(&stats.largest_group));
        assert!(stats.durable_commits >= 1);
        assert_consistent(&stats);
    }
}

#[test]
fn retried_requests_replay_and_conflicting_intents_are_refused() {
    let server = Running::start(Grouping::Bounded(2));
    let mut first = server.client();
    let mut second = server.client();
    let receipt = first.commit(&request("intent", "k", "alpha", 5)).unwrap();
    assert_eq!(
        second.commit(&request("intent", "k", "alpha", 5)).unwrap(),
        receipt
    );
    let mut stats = first.commit_stats().unwrap();
    assert_eq!(stats.positions, 1);
    assert_eq!(stats.replays, 1);
    assert!(stats.requests >= 2);

    let mut retried = second.reconnect(server.path()).unwrap();
    assert_eq!(
        retried.commit(&request("intent", "k", "alpha", 5)).unwrap(),
        receipt
    );
    stats = retried.commit_stats().unwrap();
    assert_eq!(stats.positions, 1);
    assert_eq!(stats.replays, 2);

    assert!(conflict(
        &retried.commit(&request("intent", "k", "bravo", 5))
    ));
    let refused = retried.commit_stats().unwrap();
    assert_eq!(refused.positions, 1);
    assert!(refused.rejected >= 1);

    let mut identical = vec![];
    let mut different = vec![];
    thread::scope(|scope| {
        let same: Vec<_> = (0..2)
            .map(|_| {
                let mut client = server.client();
                scope.spawn(move || client.commit(&request("race", "race", "charlie", 6)))
            })
            .collect();
        for handle in same {
            identical.push(handle.join().unwrap());
        }
        let duel: Vec<_> = (0..2)
            .map(|side| {
                let mut client = server.client();
                scope.spawn(move || client.commit(&request("duel", "duel", WORDS[side], 7)))
            })
            .collect();
        for handle in duel {
            different.push(handle.join().unwrap());
        }
    });
    let shared = identical[0].as_ref().unwrap();
    assert_eq!(identical[1].as_ref().unwrap(), shared);
    assert_eq!(different.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(different.iter().filter(|r| conflict(r)).count(), 1);
    let mut reader = server.client();
    let cut = reader.pin("main", None).unwrap();
    let winner = if different[0].is_ok() {
        WORDS[0]
    } else {
        WORDS[1]
    };
    assert_eq!(
        point_value(&mut reader, &cut, "duel", Selector::Latest).as_deref(),
        Some(winner)
    );
    let stats = reader.commit_stats().unwrap();
    assert_eq!(
        cut.sequence, 3,
        "intent, race and duel publish one position each"
    );
    assert_eq!(stats.positions, 3);
    assert_eq!(stats.replays, 3);
    assert!(stats.rejected >= 1);
}
