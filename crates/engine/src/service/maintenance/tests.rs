use super::*;
use crate::{CommitRequest, Error, Mutation, Operation, StoreOptions};

mod handoff;

fn group(id: &str, body: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: "one".into(),
            event_time: Some(12),
            operation: Operation::Put {
                payload: body.into(),
            },
        }],
    }
}

pub(super) fn sample() -> (tempfile::TempDir, Store) {
    let temp = tempfile::tempdir().unwrap();
    let mut db = Store::create(temp.path().join("db"), StoreOptions::default()).unwrap();
    for (id, body) in [("first", "early"), ("second", "middle")] {
        db.commit(&group(id, body)).unwrap();
    }
    (temp, db)
}

fn protected() -> (tempfile::TempDir, Arc<Database>) {
    let (temp, mut db) = sample();
    crate::partition::Batch::prepare(&db, 2, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    drop(db);
    let tier = temp.path().join("external");
    let mirror = temp.path().join("mirror");
    std::fs::create_dir(&tier).unwrap();
    std::fs::create_dir(&mirror).unwrap();
    let mut db =
        Store::open_bound(temp.path().join("db"), StoreOptions::default(), Some(&tier)).unwrap();
    crate::partition::Transfer::prepare(&db)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    let db = db.with_tier_mirror(&mirror, Default::default()).unwrap();
    let server = Database::new(
        db,
        false,
        1,
        Default::default(),
        None,
        Some(TierOptions {
            paused: true,
            ..Default::default()
        }),
    )
    .unwrap();
    (temp, Arc::new(server))
}

#[test]
fn automatic_protection_can_publish_a_verified_file_with_the_writer_occupied() {
    let (temp, db) = protected();
    let writer = db.writer().unwrap();
    let before = writer.info().unwrap();
    let worker = start(&db).unwrap().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let observed = loop {
        let status = db.maintenance.mirror_status(&db.reader).unwrap();
        if status.passes > 0 || db.stopping() || Instant::now() >= deadline {
            break status;
        }
        thread::sleep(Duration::from_millis(5));
    };
    db.stop();
    drop(writer);
    worker.join().unwrap().unwrap();
    assert_eq!(observed.work.created, 1);
    assert_eq!(observed.through, 2);
    assert_eq!(db.reader.info().unwrap(), before);
    assert_eq!(
        std::fs::read_dir(temp.path().join("mirror"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn no_donor_fences_the_live_binding_instead_of_silently_skipping_a_range() {
    let (temp, db) = protected();
    let path = std::fs::read_dir(temp.path().join("external"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::remove_file(path).unwrap();
    let worker = start(&db).unwrap().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !worker.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    let stopped = db.stopping();
    db.stop();
    assert!(matches!(
        worker.join().unwrap(),
        Err(Error::Corrupt(
            "neither tier nor mirror matches the catalog"
        ))
    ));
    assert!(stopped && db.poisoned());
    assert!(matches!(
        db.writer().unwrap().commit(&group("third", "late")),
        Err(Error::NeedsRecovery)
    ));
    assert_eq!(
        std::fs::read_dir(temp.path().join("mirror"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn analysis_is_outside_the_writer_and_does_not_claim_newer_writes() {
    let (_temp, db) = sample();
    let server = Database::new(db, false, 1, MaintenanceOptions::default(), None, None).unwrap();
    let mut writer = server.writer().unwrap();
    let batch = TextBatch::prepare(&server.reader, PageLimits::default())
        .unwrap()
        .unwrap();
    assert_eq!(batch.transactions(), 2);
    writer.commit(&group("third", "late")).unwrap();
    let before = writer.info().unwrap();
    batch.install(&mut writer).unwrap();
    assert_eq!(writer.info().unwrap(), before);
    assert_eq!(writer.text_progress().unwrap().unwrap().through, 2);
    let query = |n, text: &str| {
        let cut = server.reader.pin(Some(n)).unwrap();
        let a = server
            .reader
            .search(cut, text, &SearchOptions::default())
            .unwrap();
        let b = server
            .reader
            .search(
                cut,
                text,
                &SearchOptions {
                    scan: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            (a.documents, a.tokens, &a.items),
            (b.documents, b.tokens, &b.items)
        );
        a.path
    };
    assert_eq!(query(2, "middle"), SearchPath::Index);
    assert_eq!(query(3, "middle"), SearchPath::Scan);
    let next = TextBatch::prepare(&server.reader, PageLimits::default())
        .unwrap()
        .unwrap();
    assert_eq!(next.transactions(), 1);
    next.install(&mut writer).unwrap();
    assert_eq!(query(3, "late"), SearchPath::Index);
    assert_eq!(query(3, "middle"), SearchPath::Index);
    writer
        .audit_page(writer.pin(None).unwrap(), 0, PageLimits::default())
        .unwrap();
}

#[test]
fn stale_batch_never_replaces_an_advanced_prefix() {
    let (_temp, mut db) = sample();
    let prepared = TextBatch::prepare(
        &db,
        PageLimits {
            rows: 1,
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    let ready = db.index_text(None).unwrap();
    assert!(matches!(prepared.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.text_progress().unwrap(), Some(ready));
    assert!(
        TextBatch::prepare(&db, PageLimits::default())
            .unwrap()
            .is_none()
    );
}

#[test]
fn wrong_recorded_binding_cannot_be_certified_as_searchable() {
    let (_temp, db) = sample();
    let tx = db.begin_write().unwrap();
    tx.open_table(crate::schema::HISTORY)
        .unwrap()
        .insert(("one", 2), 1)
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(
        TextBatch::prepare(&db, PageLimits::default()),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn resealed_frame_cannot_hide_a_superseded_document() {
    let (_temp, db) = sample();
    let mut replacement = db
        .feed(db.pin(None).unwrap(), 1, PageLimits::default())
        .unwrap()
        .items
        .remove(0);
    replacement.events[0].predecessor = None;
    let bytes = crate::frame::encode(&replacement, &crate::RuleCompression).unwrap();
    let tx = db.begin_write().unwrap();
    tx.open_table(crate::schema::FRAMES)
        .unwrap()
        .insert(2, bytes.as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(
        TextBatch::prepare(&db, PageLimits::default()),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn scans_during_resumption_are_not_new_index_demand() {
    let (_temp, mut db) = sample();
    for i in 0..8 {
        let mut row = group(&format!("more-{i}"), "ordinary");
        row.mutations[0].entity = format!("doc/{i}");
        db.commit(&row).unwrap();
    }
    db.index_text(Some(1)).unwrap();
    let lane = Maintenance::new(
        MaintenanceOptions {
            mode: MaintenanceMode::Auto,
            ..Default::default()
        },
        None,
        None,
        &db,
    )
    .unwrap();
    let options = SearchOptions::default();
    let result = db
        .search(db.pin(None).unwrap(), "middle", &options)
        .unwrap();
    assert_eq!(result.path, SearchPath::Scan);
    for _ in 0..3 {
        lane.observe(&options, &result);
    }
    let status = lane.status(&db).unwrap();
    assert!(status.text_pending);
    assert_eq!(
        (status.selective_scans, status.selective_scan_bytes),
        (0, 0)
    );
}

#[test]
fn frame_budget_splits_batches_only_between_whole_transactions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Store::create(tmp.path().join("db"), StoreOptions::default()).unwrap();
    let large = "x".repeat(900_000);
    for n in 0..3 {
        let mut request = group(&format!("large-{n}"), &large);
        for key in ["two", "three", "four"] {
            request.mutations.push(Mutation {
                entity: key.into(),
                ..request.mutations[0].clone()
            });
        }
        db.commit(&request).unwrap();
    }
    let before = db.info().unwrap();
    let first = TextBatch::prepare(&db, PageLimits::default())
        .unwrap()
        .unwrap();
    assert_eq!(first.transactions(), 2);
    assert!((7_200_000..=MAX_FRAME_BYTES).contains(&first.decoded_bytes));
    first.install(&mut db).unwrap();
    assert_eq!(db.text_progress().unwrap().unwrap().versions, 8);
    let last = TextBatch::prepare(&db, PageLimits::default())
        .unwrap()
        .unwrap();
    assert_eq!(last.transactions(), 1);
    last.install(&mut db).unwrap();
    let ready = db.text_progress().unwrap().unwrap();
    assert!(ready.complete);
    assert_eq!(ready.versions, 12);
    assert_eq!(db.info().unwrap(), before);
}
