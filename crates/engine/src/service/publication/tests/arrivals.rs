use super::*;

#[test]
fn a_refused_prefix_does_not_dequeue_followers() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), Default::default()).unwrap();
    let mut stats = CommitStats {
        group_size: 8,
        ..Default::default()
    };
    let mut bad = put("x", "not deleted");
    bad.mutations[0].operation = Operation::Restore {
        payload: "invalid".into(),
    };
    let mut first = vec![bad];
    let mut ready = [put("accepted", "after")].into_iter();
    let out = stats.publish(&mut store, &mut first, &mut ready);
    assert!(matches!(&out[..], [Err(Error::Invalid(_))]));
    assert_eq!(stats.isolated_batches, 0);
    assert_eq!(store.info().unwrap().head, 0);
    let mut batch = vec![ready.next().unwrap()];
    let reply = stats.publish(&mut store, &mut batch, std::iter::empty());
    assert_eq!(reply[0].as_ref().unwrap().sequence, 1);
    let replay = stats.publish(&mut store, &mut batch, std::iter::empty());
    assert_eq!(replay[0].as_ref().unwrap(), reply[0].as_ref().unwrap());
    assert_eq!(
        (stats.replays, stats.durable_commits, stats.isolated_batches),
        (1, 1, 0)
    );
}

#[test]
fn arrivals_share_one_publication_only_up_to_the_configured_width() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), Default::default()).unwrap();
    store.index_text(None).unwrap();
    store.subscribe("all", 0).unwrap();
    let mut stats = CommitStats {
        group_size: 4,
        ..Default::default()
    };
    let mut batch = vec![put("one", "alpha")];
    let mut ready = (2..=5).map(|i| put(&format!("p{i}"), &format!("record{i}")));
    let receipts = stats.publish(&mut store, &mut batch, &mut ready);
    assert_eq!(batch.len(), 4);
    assert_eq!(receipts.len(), 4);
    assert_eq!(ready.next().unwrap().request_id, "p5");
    assert_eq!(
        (
            stats.requests,
            stats.positions,
            stats.durable_commits,
            stats.shared_commits
        ),
        (4, 4, 1, 1)
    );
    assert_eq!(
        (
            stats.shared_positions,
            stats.largest_group,
            stats.isolated_batches
        ),
        (4, 4, 0)
    );
    let feed = store
        .subscriber("all")
        .unwrap()
        .poll(Default::default())
        .unwrap();
    for (i, (r, row)) in receipts.into_iter().zip(batch).enumerate() {
        let ack = r.unwrap();
        assert_eq!(ack.sequence, i as u64 + 1);
        assert_eq!(feed.items[i].request_id, row.request_id);
        assert_eq!(store.commit(&row).unwrap(), ack);
        let pin = store.pin(Some(ack.sequence)).unwrap();
        let v = store
            .point(pin, "shared", Selector::Latest)
            .unwrap()
            .unwrap();
        assert_eq!(v.operation, row.mutations[0].operation);
        let token = v.operation.payload().unwrap();
        assert_eq!(
            store
                .search(pin, token, &SearchOptions::default())
                .unwrap()
                .items[0]
                .version,
            v
        );
    }
}

#[test]
fn invalid_follower_rolls_back_before_ordered_isolation_and_stops_admission() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create(dir.path().join("db"), Default::default()).unwrap();
    store.index_text(None).unwrap();
    let mut stats = CommitStats {
        group_size: 8,
        ..Default::default()
    };
    let mut batch = vec![put("a", "first")];
    let mut ready = [put("b", "second"), put("a", "first"), put("c", "third")].into_iter();
    let answer = stats.publish(&mut store, &mut batch, &mut ready);
    assert_eq!(answer.len(), 3);
    assert_eq!(answer[0].as_ref().unwrap(), answer[2].as_ref().unwrap());
    assert_eq!(answer[1].as_ref().unwrap().sequence, 2);
    assert_eq!(store.info().unwrap().head, 2);
    assert_eq!(stats.isolated_batches, 1);
    assert_eq!(stats.replays, 1);
    let mut next = vec![ready.next().unwrap()];
    let mut bad = put("bad", "not deleted");
    bad.mutations[0].operation = Operation::Restore {
        payload: "no".into(),
    };
    let out = stats.publish(&mut store, &mut next, [bad].into_iter());
    assert_eq!(out[0].as_ref().unwrap().sequence, 3);
    assert!(matches!(out[1], Err(Error::Invalid(_))));
    let mut last = vec![put("d", "last")];
    let out = stats.publish(&mut store, &mut last, [put("a", "changed")].into_iter());
    assert!(matches!(out[1], Err(Error::RequestConflict)));
    assert_eq!(out[0].as_ref().unwrap().sequence, 4);
    assert_eq!(
        (
            stats.positions,
            stats.durable_commits,
            stats.isolated_batches,
            stats.rejected
        ),
        (4, 4, 3, 2)
    );
    assert_eq!(store.text_progress().unwrap().unwrap().versions, 4);
    assert_eq!(
        store
            .audit_page(store.pin(None).unwrap(), 0, Default::default())
            .unwrap()
            .transactions,
        4
    );
}

#[test]
fn uncertain_group_includes_follower_and_does_not_retry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut store = Store::create(&root, Default::default()).unwrap();
    let mut stats = CommitStats {
        group_size: 2,
        ..Default::default()
    };
    let mut rows = vec![put("a", "first")];
    crate::commit::fail_group_health_after_sync();
    let out = stats.publish(&mut store, &mut rows, [put("b", "second")].into_iter());
    assert_eq!(out.len(), 2);
    assert!(
        out.iter()
            .all(|r| matches!(r, Err(Error::OutcomeUnknown(_))))
    );
    assert_eq!(
        (
            stats.failed,
            stats.isolated_batches,
            stats.replays,
            stats.durable_commits
        ),
        (2, 0, 0, 0)
    );
    drop(store);
    let mut store = Store::open(root, Default::default()).unwrap();
    assert_eq!(store.info().unwrap().head, 2);
    for (i, r) in rows.iter().enumerate() {
        assert_eq!(store.commit(r).unwrap().sequence, i as u64 + 1);
    }
}
