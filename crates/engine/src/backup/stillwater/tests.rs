use super::*;
use crate::{
    Condition, Cut, Delivery, Mutation, Operation, PageLimits, SearchPage, SearchPath, Selector,
    Transaction, TransactionOutcome, TransactionRequest, TransactionStatus, Version,
    backup::{encode_hex, restore, verify},
};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::{fs, sync::mpsc, thread, time::Duration};

const PROTOCOL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/stillwater-protocol.md"
));
const WAIT: Duration = Duration::from_secs(20);

fn put(entity: &str, value: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

fn request(id: &str, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![Condition::Head {}],
        mutations,
    }
}

struct Inventory {
    info: StoreInfo,
    feed: Vec<Transaction>,
    decisions: Vec<(Cut, TransactionRequest, TransactionOutcome)>,
    pending: Delivery,
    ranked: SearchPage,
    timed: Version,
}

fn seed(db: &mut Store) -> Result<Inventory> {
    db.index_text(None)?;
    let mut decisions = vec![];
    let start = db.pin(None)?;
    for n in 1..=10 {
        let base = db.pin(None)?;
        let mut rows = vec![put("a", &format!("blue {n}"), n)];
        if n == 1 {
            rows.push(put("b", "blue blue", 1));
        }
        let req = request(&format!("put-{n}"), rows);
        let out = db.transact(base, &req)?;
        assert_eq!(out.status, TransactionStatus::Committed);
        decisions.push((base, req, out));
    }
    let cut = db.pin(None)?;
    for (base, req, expected) in [
        (cut, request("read", vec![]), TransactionStatus::ReadOnly),
        (
            start,
            request("stale", vec![put("a", "refused", 1)]),
            TransactionStatus::Conflict,
        ),
    ] {
        let out = db.transact(base, &req)?;
        assert_eq!(out.status, expected);
        decisions.push((base, req, out));
    }
    db.subscribe("ledger", 0)?;
    let pending = db.subscriber("ledger")?.poll(PageLimits {
        rows: 2,
        ..Default::default()
    })?;
    assert_eq!(pending.through, 2);
    let info = db.info()?;
    let feed = db.feed(cut, 0, PageLimits::default())?;
    assert!(feed.next.is_none());
    assert_eq!(feed.items.len() as u64, info.head);
    let timed = db.point(cut, "a", Selector::EventTime(4))?.unwrap();
    assert_eq!(timed.id.transaction, 4);
    let ranked = db.search(cut, "blue", &Default::default())?;
    assert_eq!(ranked.path, SearchPath::Index);
    assert_eq!(ranked.total_hits, 2);
    Ok(Inventory {
        info,
        feed: feed.items,
        decisions,
        pending,
        ranked,
        timed,
    })
}

fn advance_checkpoint(db: &mut Store, before: &Inventory) -> Result<()> {
    let result = db.transact(db.pin(None)?, &request("later-read", vec![]))?;
    assert_eq!(result.status, TransactionStatus::ReadOnly);
    let sub = db.subscriber("ledger")?;
    assert_eq!(
        sub.ack(before.pending.token.as_deref().unwrap())?
            .acknowledged,
        2
    );
    assert_eq!(db.info()?, before.info);
    Ok(())
}

fn check_restored(db: &mut Store, old: &Inventory) -> Result<()> {
    assert_eq!(db.info()?, old.info);
    let cut = db.pin(None)?;
    let audit = db.audit_page(cut, 0, PageLimits::default())?;
    assert!(audit.next.is_none());
    assert_eq!(audit.events as u64, old.info.events);
    assert_eq!(audit.logical_payload_bytes, old.info.logical_payload_bytes);
    let feed = db.feed(cut, 0, PageLimits::default())?;
    assert!(feed.next.is_none());
    assert_eq!(feed.items, old.feed);
    assert_eq!(db.search(cut, "blue", &Default::default())?, old.ranked);
    assert_eq!(
        db.point(cut, "a", Selector::EventTime(4))?.unwrap(),
        old.timed
    );
    let sub = db.subscriber("ledger")?;
    assert_eq!(sub.status()?.acknowledged, 0);
    assert_eq!(sub.poll(PageLimits::default())?, old.pending);
    for (base, req, outcome) in &old.decisions {
        assert_eq!(db.outcome(&req.request_id)?.as_ref(), Some(outcome));
        assert_eq!(&db.transact(*base, req)?, outcome);
    }
    for id in ["later-read", "later-write", "later-delete"] {
        assert_eq!(db.outcome(id)?, None);
    }
    assert_eq!(db.info()?, old.info);
    Ok(())
}

fn trial(mode: RecoveryMode) -> Result<Json> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("source");
    let package = temp.path().join("package");
    let copy = temp.path().join("recovered");
    let mut db = Store::create_with_recovery(&root, CACHE, mode)?;
    let before = seed(&mut db)?;
    let options = BackupOptions::default();
    assert!(matches!(
        backup(&root, &package, options),
        Err(Error::Invalid("store is open"))
    ));
    assert!(!package.exists());
    let snapshot = Snapshot::pin(&db)?;
    let bytes_before = fs::metadata(root.join(STORE_FILE))?.len();
    let package_path = package.as_path();
    let (report, work, pinned_size) = thread::scope(|scope| -> Result<_> {
        let (ready, copying) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let copier = scope.spawn(move || {
            snapshot.package(package_path, options, || {
                ready.send(()).unwrap();
                resume
                    .recv_timeout(WAIT)
                    .expect("writer stalled during snapshot");
                Ok(())
            })
        });
        copying
            .recv_timeout(WAIT)
            .expect("copy did not reach old frames");
        assert!(!package.exists());
        advance_checkpoint(&mut db, &before)?;
        let deletion = Mutation {
            entity: "b".into(),
            event_time: Some(12),
            operation: Operation::Delete {
                reason: "withdrawn".into(),
            },
        };
        for req in [
            request("later-write", vec![put("a", "red", 4)]),
            request("later-delete", vec![deletion]),
        ] {
            let out = db.transact(db.pin(None)?, &req)?;
            assert_eq!(out.status, TransactionStatus::Committed);
        }
        let head = db.pin(None)?;
        assert_eq!(head.sequence, before.info.head + 2);
        assert_eq!(db.search(head, "blue", &Default::default())?.total_hits, 0);
        assert_ne!(
            db.point(head, "a", Selector::EventTime(4))?.unwrap(),
            before.timed
        );
        let size = fs::metadata(root.join(STORE_FILE))?.len();
        release.send(()).unwrap();
        let (report, work) = copier.join().unwrap()?;
        Ok((report, work, size))
    })?;
    assert_eq!(work.tables, 12);
    assert_eq!(work.max_batch, BATCH);
    assert!(work.batches > work.tables);
    assert_eq!(report.store, before.info);
    assert_eq!(verify(&package, options)?, report);
    let live = db.info()?;
    drop(db);
    // Reopen the original to prove both writer commits and the ACK survived.
    {
        let current = Store::open(&root, CACHE)?;
        assert_eq!(current.info()?, live);
        assert_eq!(current.subscriber("ledger")?.status()?.acknowledged, 2);
        for id in ["later-read", "later-write", "later-delete"] {
            assert!(current.outcome(id)?.is_some());
        }
        assert_eq!(
            current
                .audit_page(current.pin(None)?, 0, PageLimits::default())?
                .transactions as u64,
            live.head
        );
    }
    assert_eq!(restore(&package, &copy, options)?, report);
    check_restored(&mut Store::open(&copy, CACHE)?, &before)?;
    println!(
        "\nStillwater detail: {}",
        json!({
            "mode":mode,"source_bytes":bytes_before,"source_while_pinned":pinned_size,
            "staged_and_package_payload_each":report.physical_bytes,
            "rows":work.rows,"key_and_value_bytes":work.row_bytes,"destination_commits":work.batches
        })
    );
    Ok(json!({
        "mode":mode,"cut":before.info.head,"events":before.info.events,
        "outcomes":before.decisions.len(),"source_head":live.head,
        "tables":work.tables,"max_rows_per_commit":work.max_batch,
        "pending_through":before.pending.through
    }))
}

#[test]
fn writers_progress_while_one_image_is_pinned() -> Result<()> {
    let modes = [
        trial(RecoveryMode::Scan)?,
        trial(RecoveryMode::AllocatorSnapshot)?,
    ];
    println!(
        "QOREDB_STILLWATER {}",
        json!({
            "schema":"qoredb-labs/stillwater/v1","protocol_sha256":encode_hex(&Sha256::digest(PROTOCOL)),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"modes":modes
        })
    );
    Ok(())
}

#[test]
fn matching_head_and_valid_package_do_not_prove_a_single_cut() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = Store::create(temp.path().join("source"), CACHE)?;
    let before = seed(&mut db)?;
    let stage = tempfile::tempdir_in(temp.path())?;
    Snapshot::pin(&db)?.stage(stage.path(), || Ok(()))?;
    advance_checkpoint(&mut db, &before)?;
    // Negative control: substitute just the newer consumer table. The ACK
    // followed later-read, so ACK without later-read was never a source state.
    {
        let newer = db.db.begin_read().storage()?;
        let consumers = newer.open_table(CONSUMERS).storage()?;
        let row = consumers.get("ledger").storage()?.unwrap();
        let disposable = builder(CACHE)?
            .open(stage.path().join(STORE_FILE))
            .storage()?;
        let write = begin_write(&disposable, before.info.recovery_mode)?;
        write
            .open_table(CONSUMERS)
            .storage()?
            .insert("ledger", row.value())
            .storage()?;
        write.commit().storage()?;
    }
    assert!(db.outcome("later-read")?.is_some());
    drop(db);
    let package = temp.path().join("mixed");
    let target = temp.path().join("test-restore");
    let options = BackupOptions::default();
    let report = backup(stage.path(), &package, options)?;
    assert_eq!(verify(&package, options)?, report);
    assert_eq!(restore(&package, &target, options)?, report);
    let mixed = Store::open(target, CACHE)?;
    assert_eq!(mixed.info()?, before.info);
    assert_eq!(
        mixed
            .feed(mixed.pin(None)?, 0, PageLimits::default())?
            .items,
        before.feed
    );
    assert_eq!(mixed.subscriber("ledger")?.status()?.acknowledged, 2);
    assert!(mixed.outcome("later-read")?.is_none());
    Ok(())
}

#[test]
fn interrupted_or_over_cap_copy_is_not_a_backup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = Store::create(temp.path().join("source"), CACHE)?;
    let before = seed(&mut db)?;
    let path = temp.path().join("image");
    let options = BackupOptions::default();
    let stopped = Snapshot::pin(&db)?.package(&path, options, || Err(Error::Invalid("cancelled")));
    assert!(matches!(stopped, Err(Error::Invalid("cancelled"))));
    assert!(!path.exists());
    let small = Snapshot::pin(&db)?.package(&path, BackupOptions { max_bytes: 1 }, || Ok(()));
    assert!(matches!(small, Err(Error::Limit(_))));
    assert!(!path.exists());
    assert_eq!(fs::read_dir(temp.path())?.count(), 1);
    assert_eq!(db.info()?, before.info);
    advance_checkpoint(&mut db, &before)?;
    Snapshot::pin(&db)?.package(&path, options, || Ok(()))?;
    let bytes = path.join(STORE_FILE);
    let len = fs::metadata(&bytes)?.len();
    OpenOptions::new()
        .write(true)
        .open(bytes)?
        .set_len(len - 1)?;
    let restored = temp.path().join("must-not-publish");
    assert!(verify(&path, options).is_err());
    assert!(restore(&path, &restored, options).is_err());
    assert!(!restored.exists());
    Ok(())
}

#[test]
fn unknown_table_and_private_branch_refuse_instead_of_disappearing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let store = Store::create(temp.path().join("extra"), CACHE)?;
    let tx = store.begin_write()?;
    let unexpected: TableDefinition<u64, u64> = TableDefinition::new("future");
    tx.open_table(unexpected).storage()?;
    tx.commit().storage()?;
    assert!(matches!(Snapshot::pin(&store), Err(Error::Unsupported(_))));
    let mut branched = Store::create(temp.path().join("branched"), CACHE)?;
    branched.fork("private", &branched.pin(None)?.into())?;
    assert!(matches!(
        Snapshot::pin(&branched),
        Err(Error::Unsupported(_))
    ));
    Ok(())
}

#[test]
fn poisoned_authority_cancels_a_staged_copy() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = Store::create(temp.path().join("source"), CACHE)?;
    seed(&mut db)?;
    let cut = db.pin(None)?;
    let image = temp.path().join("image");
    let result = Snapshot::pin(&db)?.package(&image, BackupOptions::default(), || {
        // Damage only the disposable current state, after copying the pinned frames.
        let tx = db.begin_write()?;
        assert!(
            tx.open_table(schema::FRAMES)
                .storage()?
                .remove(1)
                .storage()?
                .is_some()
        );
        tx.commit().storage()?;
        assert!(matches!(
            db.audit_page(cut, 0, Default::default()),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        Ok(())
    });
    assert!(matches!(result, Err(Error::NeedsRecovery)));
    assert!(!image.exists());
    Ok(())
}

#[test]
fn empty_image_keeps_its_schema_while_the_writer_adds_tables() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut db = Store::create(temp.path().join("source"), CACHE)?;
    let old = db.info()?;
    let image = temp.path().join("image");
    let options = BackupOptions::default();
    let (report, work) = Snapshot::pin(&db)?.package(&image, options, || {
        seed(&mut db)?;
        Ok(())
    })?;
    assert_eq!(report.store, old);
    assert_eq!(work.tables, 6);
    assert_eq!(db.info()?.head, 10);
    drop(db);
    let dest = temp.path().join("recovered");
    assert_eq!(verify(&image, options)?, report);
    assert_eq!(restore(&image, &dest, options)?, report);
    let restored = Store::open(dest, CACHE)?;
    assert_eq!(restored.info()?, old);
    assert!(restored.outcome("read")?.is_none());
    assert!(restored.text_progress()?.is_none());
    assert!(restored.subscriber("ledger").is_err());
    Ok(())
}

#[test]
fn partitioned_external_and_two_unit_sources_are_not_standalone() -> Result<()> {
    use crate::partition::{Batch, Transfer};
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("source");
    let mut db = Store::create(&root, CACHE)?;
    seed(&mut db)?;
    Batch::prepare(&db, 4, 0)?.unwrap().install(&mut db)?;
    assert!(db.partitions()?.through > 0);
    assert!(matches!(Snapshot::pin(&db), Err(Error::Unsupported(_))));
    drop(db);
    let tier = temp.path().join("tier");
    fs::create_dir(&tier)?;
    let mut db = Store::open_bound(&root, CACHE, Some(&tier))?;
    Transfer::prepare(&db)?.unwrap().install(&mut db)?;
    assert!(db.tier()?.file_bytes > 0);
    assert!(matches!(Snapshot::pin(&db), Err(Error::Unsupported(_))));
    let split = crate::two_unit::create(temp.path().join("split"), CACHE, RecoveryMode::Scan)?;
    assert!(matches!(Snapshot::pin(&split), Err(Error::Unsupported(_))));
    Ok(())
}
