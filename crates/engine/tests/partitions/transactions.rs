//! Guarded predicates and exact retries whose read set moved to sealed ranges.

use crate::support::*;

#[test]
fn guarded_predicates_and_exact_retries_of_moved_rows() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    let mut server = Running::created_partitioned(
        &socket,
        &root,
        1,
        MaintenanceOptions::default(),
        PartitionOptions {
            rows: 4,
            hot_rows: 4,
            interval_ms: 1,
        },
    );
    let mut client = server.client();
    for i in 0..12 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 8, WAIT);
    assert_eq!(settled.info.head, 12);

    let mut transaction = client.begin_transaction("planned").unwrap();
    assert_eq!(transaction.base().sequence, 12);
    let observed = transaction
        .point(&entity(1), Selector::Latest)
        .unwrap()
        .unwrap();
    let (expected_tx, expected_body) = latest(12, 1).unwrap();
    assert_eq!(observed.id.transaction, expected_tx);
    assert_eq!(observed.operation.payload(), Some(expected_body.as_str()));
    transaction
        .write(put(&entity(1), "guarded moved", 100))
        .unwrap();
    let plan = transaction.prepare().unwrap();
    assert_eq!(plan.base.sequence, 12);
    assert_eq!(plan.request.conditions.len(), 1);

    // Four more positions seal the frame and version the plan read.
    for i in 12..16 {
        commit(&mut client, i);
    }
    let settled = wait_settled(&mut client, 12, WAIT);
    assert_eq!(settled.info.head, 16);
    let decision = plan.commit(&mut client).unwrap();
    assert_eq!(decision.status, TransactionStatus::Committed);
    assert_eq!(decision.base, Some(12));
    assert_eq!(decision.sequence, Some(17));
    assert_eq!(decision.checked_through, 16);
    assert_eq!(decision.events, 1);

    let mut fresh = client.reconnect(server.socket()).unwrap();
    assert_eq!(plan.commit(&mut fresh).unwrap(), decision);
    assert_eq!(fresh.outcome("planned").unwrap().unwrap(), decision);
    assert_eq!(fresh.pin("main", None).unwrap().sequence, 17);
    let replay = fresh.commit(&request("w0", mutation(0))).unwrap();
    assert_eq!(replay.sequence, 1);
    assert_eq!(fresh.pin("main", None).unwrap().sequence, 17);
    assert!(matches!(
        fresh.commit(&request("w0", put(&entity(0), "changed intent", 999))),
        Err(ClientError::Remote(e)) if e.code == "request_conflict"
    ));

    let mut stale = client.begin_transaction("stale").unwrap();
    stale.point(&entity(2), Selector::Latest).unwrap().unwrap();
    let mut writer = server.client();
    writer
        .commit(&request("touch", put(&entity(2), "touched", 200)))
        .unwrap();
    stale.write(put(&entity(2), "stale write", 201)).unwrap();
    let conflict = stale.commit().unwrap();
    assert_eq!(conflict.status, TransactionStatus::Conflict);
    assert_eq!(conflict.sequence, None);
    assert!(conflict.conflict.is_some());
    assert!(conflict.checked_through >= 18);
    let touched = client.pin("main", None).unwrap();
    assert_eq!(
        point(&mut client, &touched, &entity(2), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some("touched")
    );

    let current = client.pin("main", None).unwrap();
    let latest_zero = point(&mut client, &current, &entity(0), Selector::Latest).unwrap();
    assert_eq!(latest_zero.version.id.transaction, 11);
    let mut versioned = client.begin_transaction("versioned").unwrap();
    versioned
        .require(Condition::Version {
            entity: entity(0),
            version: latest_zero.version.id,
        })
        .unwrap();
    versioned.write(put(&entity(0), "versioned", 202)).unwrap();
    let verified = versioned.commit().unwrap();
    assert_eq!(verified.status, TransactionStatus::Committed);
    assert_eq!(verified.sequence, Some(19));
    assert_eq!(verified.checked_through, 18);
    let head = client.pin("main", None).unwrap();
    assert_eq!(
        point(&mut client, &head, &entity(0), Selector::Latest)
            .unwrap()
            .version
            .operation
            .payload(),
        Some("versioned")
    );
    assert_eq!(client.pin("main", None).unwrap().sequence, 19);
    server.stop();
}
