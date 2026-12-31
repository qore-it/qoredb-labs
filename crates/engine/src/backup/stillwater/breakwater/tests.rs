use super::*;
use crate::{
    PageLimits,
    backup::{restore, verify},
    partition::Batch,
};
use serde_json::json;
use trial::write;

fn source(root: &Path) -> Result<Store> {
    let mut db = Store::create(root, super::super::CACHE)?;
    for i in 0..17 {
        write(&mut db, &format!("sample-{i}"), true)?;
    }
    Ok(db)
}

#[test]
fn chunks_then_one_catalog_match_the_held_snapshot() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut db = source(&root.join("db"))?;
    let result = trial::compare(&mut db, root, || {})?;
    let live = db.info()?;
    let cut = result.image.report.store;
    let feed = db.feed(db.pin(Some(cut.head))?, 0, PageLimits::default())?;
    let read = db.outcome("read-only")?.unwrap();
    drop(db);
    for name in ["short", "whole"] {
        let path = root.join(format!("restore-{name}"));
        let report = restore(&root.join(name), &path, BackupOptions::default())?;
        assert_eq!(report.store, cut);
        let db = Store::open(path, super::super::CACHE)?;
        let pin = db.pin(None)?;
        assert_eq!(db.info()?, cut);
        assert_eq!(db.feed(pin, 0, Default::default())?.items, feed.items);
        assert_eq!(db.audit_page(pin, 0, Default::default())?.transactions, 19);
        assert_eq!(db.outcome("read-only")?.unwrap(), read);
        assert!(db.outcome("after-cut")?.is_none());
        assert_eq!(
            db.subscriber("archive")?.poll(Default::default())?,
            result.pending
        );
    }
    println!(
        "\nQOREDB_BREAKWATER {}",
        json!({
            "schema":"qoredb-labs/breakwater/v1","protocol_sha256":protocol_hash(),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "control":cut.head,"longest":result.image.longest,"final":result.image.tail,
            "head":live.head,"pins":result.image.pins
        })
    );
    Ok(())
}

#[test]
fn cancellation_stale_tip_and_damage_do_not_publish() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut db = source(&root.join("db"))?;
    let package = root.join("absent");
    let mut prefix = Prefix::start(&db, root)?;
    prefix.copy_next(&db)?;
    let stage = prefix.dir.path().to_owned();
    drop(prefix);
    assert!(!stage.exists());
    for fault in ["tip", "lost", "changed", "trailing"] {
        let mut prefix = Prefix::start(&db, root)?;
        while prefix.copied < prefix.base.head {
            prefix.copy_next(&db)?;
        }
        if fault == "tip" {
            prefix.copied -= 1;
        } else {
            let tx = begin_write(&prefix.stage.db, prefix.stage.mode)?;
            {
                let mut table = tx.open_table(schema::FRAMES).storage()?;
                match fault {
                    "lost" => {
                        table.remove(2).storage()?;
                    }
                    "changed" => {
                        table.insert(2, &[7u8][..]).storage()?;
                    }
                    "trailing" => {
                        table.insert(18, &[9u8][..]).storage()?;
                    }
                    _ => unreachable!(),
                }
            }
            tx.commit().storage()?;
        }
        assert!(matches!(
            prefix.seal(&mut db, &package, |_| Ok(())),
            Err(Error::Corrupt(_))
        ));
        assert!(!package.exists());
    }
    assert!(verify(&package, Default::default()).is_err());
    Ok(())
}

#[test]
fn refuse_reopen_changed_layout_and_excessive_tail() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = root.join("db");
    let db = source(&dir)?;
    let mut prefix = Prefix::start(&db, root)?;
    prefix.copy_next(&db)?;
    let foreign = source(&root.join("foreign"))?;
    assert_eq!(foreign.info()?.head, db.info()?.head);
    assert!(matches!(prefix.copy_next(&foreign), Err(Error::Invalid(_))));
    drop(foreign);
    drop(db);
    let mut reopened = Store::open(dir, super::super::CACHE)?;
    assert!(matches!(
        prefix.copy_next(&reopened),
        Err(Error::Invalid(_))
    ));
    drop(prefix);
    let mut prefix = Prefix::start(&reopened, root)?;
    while prefix.copied < prefix.base.head {
        prefix.copy_next(&reopened)?;
    }
    for i in 0..=BATCH {
        write(&mut reopened, &format!("extra-{i}"), true)?;
    }
    let dest = root.join("absent");
    assert!(matches!(
        prefix.seal(&mut reopened, &dest, |_| Ok(())),
        Err(Error::Limit(_))
    ));
    assert!(!dest.exists());
    let mut prefix = Prefix::start(&reopened, root)?;
    prefix.copy_next(&reopened)?;
    Batch::prepare(&reopened, 4, 0)?
        .unwrap()
        .install(&mut reopened)?;
    assert!(matches!(
        prefix.copy_next(&reopened),
        Err(Error::Unsupported(_))
    ));
    Ok(())
}
