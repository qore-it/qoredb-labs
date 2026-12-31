use super::*;
use crate::{
    Condition, Delivery, Mutation, Operation, PageLimits, StoreOptions, TransactionRequest,
    TransactionStatus, backup::verify,
};
use serde_json::json;
#[path = "../../../../tests/breakwater/scratch.rs"]
mod scratch;

pub(super) fn write(db: &mut Store, id: &str, effect: bool) -> Result<()> {
    let req = TransactionRequest {
        request_id: id.into(),
        conditions: vec![Condition::Head {}],
        mutations: if effect {
            vec![Mutation {
                entity: "guard".into(),
                event_time: Some(7),
                operation: Operation::Put { payload: id.into() },
            }]
        } else {
            vec![]
        },
    };
    let result = db.transact(db.pin(None)?, &req)?;
    let expected = if effect {
        TransactionStatus::Committed
    } else {
        TransactionStatus::ReadOnly
    };
    assert_eq!(result.status, expected);
    Ok(())
}

pub(super) struct Comparison {
    pub image: Image,
    pub pending: Delivery,
    pub control_bytes: u64,
    pub control_batches: u64,
}

pub(super) fn compare(db: &mut Store, dir: &Path, mut check: impl FnMut()) -> Result<Comparison> {
    let mut prefix = Prefix::start(db, dir)?;
    assert!(prefix.base.head > BATCH as u64);
    prefix.copy_next(db)?;
    write(db, "between", true)?;
    db.subscribe("archive", prefix.base.head)?;
    let pending = db.subscriber("archive")?.poll(PageLimits::default())?;
    assert_eq!(pending.through, prefix.base.head + 1);
    assert!(pending.token.is_some());
    while prefix.copied < prefix.base.head {
        prefix.copy_next(db)?;
        if prefix.pins.is_multiple_of(128) {
            check();
        }
    }
    write(db, "before-cut", true)?;
    write(db, "read-only", false)?;
    check();
    // No source mutation between the control snapshot and the final pin.
    let control = dir.join("whole");
    let (held, bill) = Snapshot::pin(db)?.package(&control, BackupOptions::default(), || Ok(()))?;
    check();
    let image = prefix.seal(db, &dir.join("short"), |live| {
        write(live, "after-cut", true)?;
        let acknowledged = live
            .subscriber("archive")?
            .ack(pending.token.as_deref().unwrap())?;
        assert_eq!(acknowledged.acknowledged, pending.through);
        Ok(())
    })?;
    check();
    assert_eq!(held.store, image.report.store);
    assert_eq!(image.work.tables, bill.tables);
    assert_eq!(image.work.rows, bill.rows);
    assert_eq!(image.work.row_bytes, bill.row_bytes);
    assert_eq!(image.work.max_batch, BATCH);
    assert_eq!(image.longest, BATCH as u64);
    assert_eq!(image.tail, 2);
    assert_eq!(image.pins, (held.store.head - 2).div_ceil(BATCH as u64) + 1);
    assert_eq!(db.info()?.head, held.store.head + 1);
    assert!(db.outcome("after-cut")?.is_some());
    assert_eq!(verify(&control, BackupOptions::default())?, held);
    assert_eq!(
        verify(&dir.join("short"), BackupOptions::default())?,
        image.report
    );
    Ok(Comparison {
        image,
        pending,
        control_batches: bill.batches,
        control_bytes: held.physical_bytes,
    })
}

#[test]
#[ignore = "requires the complete release-only 100 GB fixture"]
fn copy_history() -> Result<()> {
    let root = scratch::directory();
    let before = scratch::load(&root, &format!("prefix-{}.json", scratch::COUNT));
    assert_eq!(
        before["store_id"],
        scratch::load(&root, "genesis.json")["store_id"]
    );
    let mut db = Store::open(root.join("source"), StoreOptions::default())?;
    let info = db.info()?;
    assert_eq!(json!(info), before);
    assert_eq!(info.logical_payload_bytes, scratch::BYTES);
    assert_eq!(info.head, scratch::COUNT);
    assert_eq!(info.events, scratch::COUNT * 4);
    let options = BackupOptions::default();
    assert!(!root.join("whole").exists() && !root.join("short").exists());
    assert!(matches!(
        backup(&root.join("source"), &root.join("refused"), options),
        Err(Error::Invalid("store is open"))
    ));
    let mut peak = scratch::check_space(&root);
    let comparison = compare(&mut db, &root, || {
        peak = peak.max(scratch::check_space(&root))
    })?;
    let current = db.info()?;
    drop(db);
    let image = comparison.image;
    let details = json!({
        "frames":info.stored_frame_bytes,"source_after":current.head,
        "live_file":root.join("source/store.qdb").metadata()?.len(),
        "snapshot":image.report.store.head,
        "retained_at_cut":image.report.store.logical_payload_bytes,
        "whole_frame_pin":image.report.store.head,
        "short_frame_pin":image.longest,"short_frame_pins":image.pins,
        "catalog_pin_frames":image.tail,"catalog_pin_frame_bytes":image.frozen_bytes,
        "copied_rows":image.work.rows,"copied_tables":image.work.tables,
        "encoded_keys_and_values":image.work.row_bytes,
        "whole_commits":comparison.control_batches,"short_commits":image.work.batches,
        "whole_file":comparison.control_bytes,"short_file":image.report.physical_bytes,
        "sampled_scratch":peak
    });
    scratch::record(
        &root,
        "copied.json",
        &json!({
            "protocol":protocol_hash(),"detail":details,"live":current,
            "image":image.report,"pending":comparison.pending
        }),
    );
    println!("\nBreakwater copy: {details}");
    Ok(())
}

// Independent of the stage counters and file layout: compare each actual
// table in the two closed packages, including the entire immutable prefix.
#[test]
#[ignore = "read-only cross-check of the two generated 100 GB packages"]
fn compare_images() -> Result<()> {
    use super::super::{CONSUMERS, GUARDED};
    use crate::backup::{PinnedStore, open_read_only};
    use redb::{Key, ReadTransaction, ReadableTable, TableDefinition, Value};

    fn equal<K: Key + 'static, V: Value + 'static>(
        a: &ReadTransaction,
        b: &ReadTransaction,
        def: TableDefinition<'_, K, V>,
    ) -> Result<u64> {
        let left = a.open_table(def).storage()?;
        let right = b.open_table(def).storage()?;
        let mut rows = 0;
        for (old, new) in left.iter().storage()?.zip(right.iter().storage()?) {
            let (x, y) = old.storage()?;
            let (k, v) = new.storage()?;
            assert!(K::as_bytes(&x.value()).as_ref() == K::as_bytes(&k.value()).as_ref());
            assert!(V::as_bytes(&y.value()).as_ref() == V::as_bytes(&v.value()).as_ref());
            rows += 1;
        }
        assert_eq!(rows, left.len().storage()?);
        assert_eq!(rows, right.len().storage()?);
        Ok(rows)
    }

    let root = scratch::directory();
    let ledger = scratch::load(&root, "copied.json");
    assert_eq!(ledger["protocol"], protocol_hash());
    let pin = |name: &str| PinnedStore::open(&root.join(name).join(crate::STORE_FILE));
    let whole = pin("whole")?;
    let short = pin("short")?;
    let left = open_read_only(&whole)?;
    let right = open_read_only(&short)?;
    let a = left.begin_read().storage()?;
    let b = right.begin_read().storage()?;
    for read in [&a, &b] {
        assert_eq!(read.list_tables().storage()?.count(), 8);
        assert_eq!(read.list_multimap_tables().storage()?.count(), 0);
        assert_eq!(json!(schema::read_info(read)?), ledger["image"]["store"]);
    }
    let sizes = [
        equal(&a, &b, schema::METADATA)?,
        equal(&a, &b, schema::FRAMES)?,
        equal(&a, &b, schema::REQUESTS)?,
        equal(&a, &b, schema::ENTITIES)?,
        equal(&a, &b, schema::HISTORY)?,
        equal(&a, &b, schema::TIME)?,
        equal(&a, &b, GUARDED)?,
        equal(&a, &b, CONSUMERS)?,
    ];
    assert_eq!(sizes[1], scratch::COUNT + 2);
    assert_eq!(
        sizes.iter().sum::<u64>(),
        ledger["detail"]["copied_rows"].as_u64().unwrap()
    );
    println!("\nBreakwater equal rows: {sizes:?}");
    Ok(())
}
