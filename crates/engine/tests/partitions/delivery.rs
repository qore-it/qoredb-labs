//! An outstanding subscriber delivery survives movement underneath it.

use crate::support::*;

#[test]
fn outstanding_delivery_survives_movement_of_its_frames() {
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
            hot_rows: 0,
            interval_ms: 1,
        },
    );
    let mut consumer = server.client();
    consumer.subscribe("sink", 0).unwrap();
    for i in 0..12 {
        commit(&mut consumer, i);
    }
    let settled = wait_settled(&mut consumer, 12, WAIT);
    assert_eq!(settled.info.head, 12);
    let limits = PageLimits {
        rows: 6,
        ..Default::default()
    };
    let outstanding = consumer.poll("sink", limits, 0).unwrap();
    assert_eq!((outstanding.after, outstanding.through), (0, 6));
    assert_eq!(outstanding.items.len(), 6);
    assert_eq!(outstanding.items[5].request_id, "w5");
    let token = outstanding.token.clone().expect("an outstanding delivery");

    let mut writer = server.client();
    for i in 12..16 {
        commit(&mut writer, i);
    }
    let moved = wait_settled(&mut consumer, 16, WAIT);
    assert_eq!(moved.info.head, 16);
    assert_eq!(moved.info.hot_rows, 0);
    assert_eq!(
        consumer.poll("sink", limits, 0).unwrap(),
        outstanding,
        "unacknowledged work keeps the identical page after movement"
    );
    let mut other = server.client();
    assert_eq!(
        other.poll("sink", limits, 0).unwrap(),
        outstanding,
        "another consumer sees the same durable outstanding offer"
    );
    let status = other.subscription("sink").unwrap();
    assert_eq!(status.acknowledged, 0);
    assert_eq!(status.pending_through, Some(6));
    assert_eq!(status.lag, 16);

    assert_eq!(consumer.ack("sink", &token).unwrap().acknowledged, 6);
    let second = consumer.poll("sink", limits, 0).unwrap();
    assert_eq!((second.after, second.through), (6, 12));
    assert_eq!(
        second
            .items
            .iter()
            .map(|item| item.sequence)
            .collect::<Vec<_>>(),
        (7..=12).collect::<Vec<_>>()
    );
    consumer.ack("sink", &second.token.unwrap()).unwrap();
    let last = consumer.poll("sink", limits, 0).unwrap();
    assert_eq!((last.after, last.through), (12, 16));
    assert_eq!(
        last.items
            .iter()
            .map(|item| item.sequence)
            .collect::<Vec<_>>(),
        (13..=16).collect::<Vec<_>>()
    );
    assert_eq!(consumer.ack("sink", &last.token.unwrap()).unwrap().lag, 0);
    assert_eq!(consumer.subscription("sink").unwrap().lag, 0);
    server.stop();
}
