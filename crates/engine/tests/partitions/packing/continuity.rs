//! Pins, subscriptions and guarded reads across packed sealing and restart.
use super::*;
use qoredb::service::FramePacking;

#[test]
fn packed_history_keeps_pins_subscriptions_searches_and_guarded_outcomes() {
    let dir = temp();
    let root = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    seed(&root, 24);
    Store::open(&root, StoreOptions::default())
        .unwrap()
        .index_text(None)
        .unwrap();
    fs::create_dir(&objects).unwrap();

    let mut original = Running::legacy(&socket, &root, Legacy::Bind);
    let mut reader = original.client();
    let cut = reader.pin("main", None).unwrap();
    reader.fork("draft", &cut).unwrap();
    let inherited = reader.pin("draft", None).unwrap();
    reader.subscribe("consumer", 0).unwrap();
    let limits = PageLimits {
        rows: 5,
        ..Default::default()
    };
    let outstanding = reader.poll("consumer", limits, 0).unwrap();
    let before = reader.feed(&cut, 0, limits).unwrap();
    let seeded = reader.info().unwrap();
    let retried = reader.commit(&request("w4", mutation(4))).unwrap();
    original.stop();

    let mut server = serve(
        &root,
        &objects,
        &socket,
        FramePacking::Temporal,
        ROWS,
        TierReadMode::Whole,
    );
    let mut c = server.client();
    let key = "pack/meter";
    let base = format!("packtoken {}", noise(101, 4096));
    for i in 24..32 {
        let payload = if i == 24 {
            base.clone()
        } else {
            near_copy(&base, 110 + i as u64, 12)
        };
        assert_eq!(
            write(&mut c, &format!("p{i}"), key, &payload, i as i64 + 1).sequence,
            i as u64 + 1
        );
    }
    wait_packed(&mut c, 32);

    let info = c.info().unwrap();
    let status = c.packing().unwrap();
    assert_eq!(status.store_id, info.store_id);
    assert!(matches!(&status.mode, FramePacking::Temporal));
    assert!(status.packed_layout);
    assert_eq!((status.head, status.through), (32, 32));
    assert_eq!((status.batches, status.transactions), (8, 32));
    assert!(
        status.temporal > 0 && status.anchor_bytes > 0,
        "the repeated near copies must install dictionary records"
    );
    assert_eq!(
        status.independent + status.temporal + status.unchanged,
        status.transactions
    );
    let totals = c.compaction().unwrap();
    assert!(totals.enabled && totals.compact_layout);
    assert_eq!(totals.transactions, 32);
    assert!(totals.input_bytes >= seeded.stored_frame_bytes);

    // Nothing above the packed prefix changed for old pins or consumers.
    assert_eq!(c.poll("consumer", limits, 0).unwrap(), outstanding);
    let page = c.feed(&cut, 0, limits).unwrap();
    assert_eq!(&page.items, &before.items);
    assert_eq!(
        (page.next, page.decoded_bytes),
        (before.next, before.decoded_bytes)
    );
    assert_latest(&mut c, &inherited, 24);
    assert_same_answer(&mut c, &cut, "amber", SearchSelector::All, 24);
    assert_eq!(c.commit(&request("w4", mutation(4))).unwrap(), retried);
    assert_eq!(
        c.outcome("w4").unwrap().unwrap().status,
        TransactionStatus::Committed
    );

    // A guarded read observes a dictionary-coded version and retries by identity.
    let mut tx = c.begin_transaction("guarded").unwrap();
    let observed = tx.point(key, Selector::Latest).unwrap().unwrap();
    assert_eq!(
        observed.id,
        VersionId {
            transaction: 32,
            ordinal: 0
        },
        "the latest version is the second dictionary record of its range"
    );
    tx.require(Condition::Version {
        entity: key.into(),
        version: observed.id,
    })
    .unwrap();
    tx.write(put(key, "guarded packed value", 90)).unwrap();
    let plan = tx.prepare().unwrap();
    let unrelated = c
        .commit(&request("unrelated", put(&entity(2), "moved", 91)))
        .unwrap();
    let outcome = plan.commit(&mut c).unwrap();
    assert_eq!(outcome.status, TransactionStatus::Committed);
    assert_eq!(outcome.sequence, Some(unrelated.sequence + 1));
    assert_eq!(
        write(&mut c, "p35", key, &noise(120, 2048), 92).sequence,
        35
    );
    assert_eq!(
        write(&mut c, "p36", key, &noise(121, 2048), 93).sequence,
        36
    );
    wait_packed(&mut c, 36);
    assert_eq!(plan.commit(&mut c).unwrap(), outcome);
    assert_eq!(c.outcome("guarded").unwrap(), Some(outcome.clone()));

    let stale = TransactionRequest {
        request_id: "stale-packed".into(),
        conditions: vec![Condition::Version {
            entity: key.into(),
            version: observed.id,
        }],
        mutations: vec![put(key, "stale packed value", 94)],
    };
    let refused = c.transact(plan.base, &stale).unwrap();
    assert_eq!(refused.status, TransactionStatus::Conflict);
    assert_eq!(refused.sequence, None);
    assert_eq!(c.outcome("stale-packed").unwrap(), Some(refused));

    // A branch forked after packing keeps private edits and no ancestor frames.
    let head = c.pin("main", None).unwrap();
    c.fork("packed-branch", &head).unwrap();
    let branch = c.pin("packed-branch", None).unwrap();
    let edit = TransactionRequest {
        request_id: "branch-edit".into(),
        conditions: vec![],
        mutations: vec![put(&entity(4), "branch value", 95)],
    };
    let changed = c.branch_transact(&branch, &edit).unwrap();
    assert_eq!(changed.outcome.status, TransactionStatus::Committed);
    let local = c.pin("packed-branch", None).unwrap();
    let value = point(&mut c, &local, &entity(4), Selector::Latest).unwrap();
    assert_eq!(value.version.operation.payload(), Some("branch value"));
    assert_eq!(value.origin, "packed-branch");
    assert_latest(&mut c, &cut, 24);
    server.stop();

    // A durable replacement without packing still serves the packed prefix.
    let mut reopened = reopen(&root, &objects, &socket);
    let mut r = reopened.client();
    let status = r.packing().unwrap();
    assert!(status.packed_layout, "packed layout survives the restart");
    assert!(matches!(&status.mode, FramePacking::Off));
    assert_eq!((status.head, status.through), (36, 36));
    assert_eq!(
        status.batches
            + status.transactions
            + status.independent
            + status.temporal
            + status.unchanged
            + status.input_bytes
            + status.output_bytes
            + status.saved_bytes
            + status.anchor_bytes,
        0,
        "counters stay since-bind only"
    );
    assert_eq!(r.poll("consumer", limits, 0).unwrap(), outstanding);
    assert_eq!(&r.feed(&cut, 0, limits).unwrap().items, &before.items);
    assert_latest(&mut r, &inherited, 24);
    assert_same_answer(&mut r, &cut, "amber", SearchSelector::All, 24);
    assert_eq!(r.commit(&request("w4", mutation(4))).unwrap(), retried);
    assert_eq!(plan.commit(&mut r).unwrap(), outcome);
    assert_eq!(
        r.ack("consumer", outstanding.token.as_ref().unwrap())
            .unwrap()
            .lag,
        31
    );
    reopened.stop();
}
