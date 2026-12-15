//! Branch history over sealed main ranges and independent branch writes.

use crate::support::*;

#[test]
fn branches_inherit_moved_main_data_and_write_independently() {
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
    for i in 0..20 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 16, WAIT);
    assert_eq!(settled.info.head, 20);
    let main = client.pin("main", None).unwrap();
    let fork = client.fork("draft", &main).unwrap();
    let draft = client.pin("draft", None).unwrap();
    assert_eq!(draft.sequence, 20);
    assert_eq!(draft.branch, "draft");

    for e in 0..ENTITIES {
        let (transaction, body) = latest(20, e).unwrap();
        let inherited = point(&mut client, &draft, &entity(e), Selector::Latest).unwrap();
        assert_eq!(inherited.origin, "main");
        assert_eq!(inherited.origin_id, main.store_id);
        assert_eq!(
            inherited.version.id,
            VersionId {
                transaction,
                ordinal: 0
            }
        );
        assert_eq!(
            inherited.version.operation.payload(),
            Some(body.as_str()),
            "inherited {}",
            entity(e)
        );
    }
    let sealed = point(
        &mut client,
        &draft,
        &entity(4),
        Selector::Exact(VersionId {
            transaction: 5,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert_eq!(sealed.origin, "main");
    assert_eq!(
        sealed.version.operation.payload(),
        Some(payload(4).as_str())
    );
    let history = client
        .history(&draft, &entity(3), 0, PageLimits::default())
        .unwrap();
    assert_eq!(
        history
            .items
            .iter()
            .map(|item| item.version.id.transaction)
            .collect::<Vec<_>>(),
        [4, 14]
    );
    assert!(history.items.iter().all(|item| item.origin == "main"));

    let base = client.pin("draft", None).unwrap();
    let written = client
        .branch_transact(
            &base,
            &TransactionRequest {
                request_id: "draft-1".into(),
                conditions: vec![],
                mutations: vec![put(&entity(3), "branch override", 99)],
            },
        )
        .unwrap();
    assert_eq!(written.branch_id, fork.branch_id);
    assert_eq!(written.outcome.status, TransactionStatus::Committed);
    assert_eq!(
        client
            .branch_outcome("draft", "draft-1")
            .unwrap()
            .unwrap()
            .outcome
            .sequence,
        written.outcome.sequence
    );
    let sibling = client.fork("sibling", &main).unwrap();
    let sibling_base = client.pin("sibling", None).unwrap();
    assert_eq!(sibling_base.sequence, 20);
    let (_, main_body) = latest(20, 3).unwrap();
    assert_eq!(
        point(&mut client, &main, &entity(3), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some(main_body.as_str()),
        "a branch write must not change main"
    );
    let inherited = point(&mut client, &draft, &entity(3), Selector::Latest).unwrap();
    assert_eq!(inherited.origin, "main");
    assert_eq!(
        inherited.version.operation.payload(),
        Some(main_body.as_str())
    );
    let draft = client.pin("draft", None).unwrap();
    assert_eq!(draft.sequence, 21);
    let draft_latest = point(&mut client, &draft, &entity(3), Selector::Latest).unwrap();
    assert_eq!(draft_latest.origin, "draft");
    assert_eq!(draft_latest.predecessor_origin.as_deref(), Some("main"));
    assert_eq!(
        draft_latest.version.operation.payload(),
        Some("branch override")
    );
    assert_eq!(
        point(&mut client, &sibling_base, &entity(3), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some(main_body.as_str()),
        "a sibling sees only its own parent"
    );
    let history = client
        .history(&draft, &entity(3), 0, PageLimits::default())
        .unwrap();
    let top = history.items.last().unwrap();
    assert_eq!(top.origin, "draft");
    assert_eq!(top.predecessor_origin.as_deref(), Some("main"));
    assert_eq!(top.version.operation.payload(), Some("branch override"));

    let sibling_write = client
        .branch_transact(
            &sibling_base,
            &TransactionRequest {
                request_id: "sibling-1".into(),
                conditions: vec![],
                mutations: vec![put(&entity(5), "sibling override", 98)],
            },
        )
        .unwrap();
    assert_eq!(sibling_write.branch_id, sibling.branch_id);
    assert_eq!(
        point(&mut client, &draft, &entity(5), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some(latest(20, 5).unwrap().1.as_str())
    );
    assert_eq!(
        point(&mut client, &main, &entity(5), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some(latest(20, 5).unwrap().1.as_str())
    );
    assert_eq!(client.pin("main", None).unwrap().sequence, 20);
    server.stop();
}
