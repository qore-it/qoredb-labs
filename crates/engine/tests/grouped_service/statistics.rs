//! Reported bounds, scalar accounting and rejected main commits.

use crate::support::*;

#[test]
fn every_bound_is_reported_and_a_fresh_server_counts_nothing() {
    for size in 1..=8 {
        let server = Running::start(Grouping::Bounded(size));
        let mut reader = server.client();
        let mut writer = server.client();
        assert_eq!(reader.commit_stats().unwrap().group_size, size);
        assert_idle(&reader.commit_stats().unwrap());
        assert_idle(&writer.commit_stats().unwrap());
        let receipt = writer.commit(&request("first", "k", "alpha", 1)).unwrap();
        assert_eq!(receipt.sequence, 1);
        let stats = reader.commit_stats().unwrap();
        assert_eq!(stats.group_size, size);
        assert_eq!(stats.requests, 1);
        assert_eq!(stats.positions, 1);
        assert_eq!(stats.durable_commits, 1);
        assert_eq!(stats.shared_commits, 0);
        assert_eq!(stats.shared_positions, 0);
        assert_eq!(stats.replays, 0);
        assert_eq!(stats.rejected, 0);
        assert_eq!(stats.largest_group, 1);
        assert_consistent(&stats);
    }
}

#[test]
fn group_sizes_outside_the_bound_are_refused() {
    for size in [0, 9, usize::MAX] {
        let dir = permissive_dir();
        let path = dir.path().join("db.sock");
        let store = indexed_store(dir.path());
        let error = match Server::bind_grouped(store, &path, ServerOptions::default(), size) {
            Ok(_) => panic!("group size {size} was accepted"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}

#[test]
fn the_scalar_path_charges_one_position_and_one_durable_commit_per_request() {
    for grouping in [Grouping::Bounded(1), Grouping::Direct] {
        let server = Running::start(grouping);
        let mut client = server.client();
        let mut receipts = Vec::new();
        for (round, word) in WORDS.iter().take(3).enumerate() {
            let receipt = client
                .commit(&request(&format!("r{round}"), "k", word, round as i64))
                .unwrap();
            receipts.push(receipt);
        }
        let sequences: Vec<u64> = receipts.iter().map(|r| r.sequence).collect();
        assert_eq!(sequences, [1, 2, 3]);
        let cut = client.pin("main", None).unwrap();
        let items = feed(&mut client, &cut);
        assert_eq!(items.len(), 3);
        for (round, item) in items.iter().enumerate() {
            assert_eq!(item.sequence, round as u64 + 1);
            assert_eq!(item.request_id, format!("r{round}"));
            assert_eq!(item.events.len(), 1);
            assert_eq!(
                item.events[0].version.operation.payload(),
                Some(WORDS[round])
            );
        }
        let stats = client.commit_stats().unwrap();
        assert_eq!(stats.requests, 3);
        assert_eq!(stats.positions, 3);
        assert_eq!(stats.durable_commits, 3);
        assert_eq!(stats.shared_commits, 0);
        assert_eq!(stats.shared_positions, 0);
        assert_eq!(stats.replays, 0);
        assert_eq!(stats.rejected, 0);
        assert_eq!(stats.largest_group, 1);
        match grouping {
            Grouping::Bounded(size) => {
                assert_eq!(stats.group_size, size);
                assert_consistent(&stats);
            }
            Grouping::Direct => assert_eq!(stats.group_size, 1, "bind stays scalar"),
        }
    }
}

#[test]
fn invalid_main_commits_are_rejected_without_publishing() {
    let server = Running::start(Grouping::Bounded(3));
    let mut client = server.client();
    let duplicate = CommitRequest {
        request_id: "twice".into(),
        mutations: vec![put("k", "alpha", 1), put("k", "bravo", 2)],
    };
    assert!(
        matches!(client.commit(&duplicate), Err(ClientError::Remote(e)) if e.code == "invalid")
    );
    let oversized = CommitRequest {
        request_id: "huge".into(),
        mutations: vec![put("k", &"x".repeat(MAX_VALUE_BYTES + 1), 1)],
    };
    assert!(matches!(client.commit(&oversized), Err(ClientError::Remote(e)) if e.code == "limit"));
    let unnamed = CommitRequest {
        request_id: String::new(),
        mutations: vec![put("k", "alpha", 1)],
    };
    assert!(matches!(client.commit(&unnamed), Err(ClientError::Remote(e)) if e.code == "invalid"));
    let stats = client.commit_stats().unwrap();
    assert_eq!(stats.positions, 0);
    assert_eq!(stats.durable_commits, 0);
    assert_eq!(stats.largest_group, 0);
    assert_eq!(stats.rejected, 3);
    assert!(stats.requests >= 3);
    assert_eq!(client.info().unwrap().head, 0);

    let wire = CommitRequest {
        request_id: "wire".into(),
        mutations: vec![put("k", &"y".repeat(MAX_REQUEST), 1)],
    };
    assert!(matches!(client.commit(&wire), Err(ClientError::Invalid(_))));
    let mut fresh = client.reconnect(server.path()).unwrap();
    assert_eq!(fresh.commit_stats().unwrap().rejected, 3);
    let receipt = fresh.commit(&request("good", "k", "alpha", 4)).unwrap();
    assert_eq!(receipt.sequence, 1);
    let stats = fresh.commit_stats().unwrap();
    assert_eq!(stats.positions, 1);
    assert_eq!(stats.requests, 4);
    assert_eq!(fresh.pin("main", None).unwrap().sequence, 1);
}
