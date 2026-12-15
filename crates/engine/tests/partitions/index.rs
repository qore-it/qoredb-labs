//! Online text maintenance racing with movement of the frames it indexes.

use crate::support::*;

#[test]
fn eager_text_backfill_and_movement_agree_on_the_same_cut() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    seed(&root, 40);
    let mut server = Running::partitioned(
        &socket,
        &root,
        4,
        MaintenanceOptions {
            mode: MaintenanceMode::Eager,
            rows: 8,
            interval_ms: 1,
        },
        PartitionOptions {
            rows: 2,
            hot_rows: 0,
            interval_ms: 1,
        },
    );
    let mut client = server.client();
    let ready = wait_maintenance(&mut client, WAIT, |status| {
        status.head == 40
            && !status.text_pending
            && status
                .text
                .is_some_and(|text| text.complete && text.through == 40)
    });
    assert_eq!(ready.options.mode, MaintenanceMode::Eager);
    let text = ready.text.expect("eager text index");
    assert!(text.complete);
    assert_eq!(text.through, 40);
    assert_eq!(ready.text_transactions, 40);
    assert!(ready.text_batches > 0);
    let settled = wait_settled(&mut client, 40, WAIT);
    assert_eq!(settled.info.head, 40);
    assert_eq!(settled.info.hot_rows, 0);
    assert!(settled.batches > 0);
    assert_eq!(settled.moved_transactions, 40);
    assert!(settled.max_batch_transactions <= 2);
    let head = client.pin("main", None).unwrap();
    assert_latest(&mut client, &head, 40);
    assert_same_answer(
        &mut client,
        &head,
        "target",
        SearchSelector::One(Selector::Latest),
        40,
    );
    assert_same_answer(&mut client, &head, "target", SearchSelector::All, 40);
    server.stop();
}

#[test]
fn automatic_text_creation_after_selective_scans_races_movement() {
    let dir = temp();
    let root = dir.path().join("data");
    let socket = dir.path().join("db.sock");
    seed(&root, 40);
    let mut server = Running::partitioned(
        &socket,
        &root,
        4,
        MaintenanceOptions {
            mode: MaintenanceMode::Auto,
            rows: 8,
            interval_ms: 1,
        },
        PartitionOptions {
            rows: 2,
            hot_rows: 0,
            interval_ms: 10,
        },
    );
    let mut client = server.client();
    let head = client.pin("main", None).unwrap();
    assert_eq!(head.sequence, 40);
    for _ in 0..3 {
        let page = client
            .search(
                &head,
                "target",
                &SearchOptions {
                    selector: SearchSelector::One(Selector::Latest),
                    rows: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(page.path, SearchPath::Scan);
        assert_eq!(page.total_hits, 2);
        assert_eq!(page.documents, 10);
        assert_eq!(page.cut, head);
    }
    let observed = client.maintenance().unwrap();
    assert_eq!(observed.options.mode, MaintenanceMode::Auto);
    assert_eq!(observed.selective_scans, 3);
    let ready = wait_maintenance(&mut client, WAIT, |status| {
        status.head == 40
            && !status.text_pending
            && status
                .text
                .is_some_and(|text| text.complete && text.through == 40)
    });
    assert!(ready.text_batches > 0);
    assert_eq!(ready.text_transactions, 40);
    let settled = wait_settled(&mut client, 40, WAIT);
    assert!(settled.batches > 0);
    assert_eq!(settled.moved_transactions, 40);
    assert_latest(&mut client, &head, 40);
    assert_same_answer(
        &mut client,
        &head,
        "target",
        SearchSelector::One(Selector::Latest),
        40,
    );
    assert_same_answer(&mut client, &head, "target", SearchSelector::All, 40);
    server.stop();
}
