use super::archive::{Gate, Overlay};
use super::*;
use crate::CommitRequest;
use std::fs;

fn setup(root: &Path) -> Result<Report> {
    let mut db = Store::create(root.join("source"), CACHE)?;
    db.commit(&CommitRequest {
        request_id: "one".into(),
        mutations: vec![put("first", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    provision(root, info)
}

#[test]
fn transfer_and_recover_at_the_latest_reply() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = setup(temp.path())?;
    let result = trial::exercise(temp.path(), &base, 24)?;
    assert_eq!(result["protected"], 24);
    assert_eq!(result["events"], 19);
    assert_eq!(result["consumer"], 9);
    assert_eq!(result["pending"], 10);
    println!(
        "\nQOREDB_MOORING {}",
        json!({
            "schema":"qoredb-labs/mooring/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "protected":result["protected"],"head":result["head"],"events":result["events"],
            "covered":result["clock"]["total_applied"],"replayed":result["replayed"],
            "pending":result["pending"],"acked":result["consumer"]
        })
    );
    Ok(())
}

#[test]
fn refuse_ninth_then_resume_from_atomic_fold() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = setup(root)?;
    let mut db = Store::open(root.join("source"), CACHE)?;
    let old = db.pin(Some(0))?;
    let mut gate = Gate::new(root, &base.sha256)?;
    let mut index = Overlay::new(root, gate.tip.clone())?;
    let mut tips = vec![];
    for _ in 0..LIMIT {
        tips.push(gate.submit(&mut db, old, 16, index.cursor.n)?);
    }
    let before = db.info()?;
    assert!(matches!(
        gate.submit(&mut db, old, 16, index.cursor.n),
        Err(Error::Limit(_))
    ));
    assert_eq!(db.info()?, before);
    assert!(db.outcome("mooring/9")?.is_none());
    assert!(index.fold(&gate.queue, &tips[1], false).is_err());
    assert!(matches!(
        index.fold(&gate.queue, &tips[0], true),
        Err(Error::Invalid(_))
    ));
    drop(index);
    let mut index = Overlay::open(root)?;
    assert_eq!((index.cursor.n, index.rows), (0, 0));
    index.fold(&gate.queue, &tips[0], false)?;
    let latest = gate.submit(&mut db, old, 16, index.cursor.n)?;
    assert_eq!(latest.n, 9);
    drop(index);
    let (recovered, debt) = Overlay::recover(root, &base.sha256, &latest)?;
    assert_eq!((recovered.cursor.n, debt), (9, 8));
    Ok(())
}

#[test]
fn reject_stale_latest_missing_changed_and_reordered_images() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = setup(root)?;
    let mut db = Store::open(root.join("source"), CACHE)?;
    let old = db.pin(Some(0))?;
    let mut gate = Gate::new(root, &base.sha256)?;
    let initial = gate.tip.clone();
    drop(Overlay::new(root, initial.clone())?);
    let first = gate.submit(&mut db, old, 16, 0)?;
    let previous = fs::read(gate.witness.join("latest"))?;
    let info = db.info()?;
    let latest = gate.submit(&mut db, old, 16, 0)?;
    assert_eq!(db.info()?, info); // a read-only reply at an unchanged head
    assert!(Overlay::recover(root, "foreign", &latest).is_err());
    assert!(Overlay::recover(root, &base.sha256, &first).is_err());
    let first_path = gate.queue.join("row-1");
    let second_path = gate.queue.join("row-2");
    let b1 = fs::read(&first_path)?;
    let b2 = fs::read(&second_path)?;
    fs::remove_file(&first_path)?;
    assert!(Overlay::recover(root, &base.sha256, &latest).is_err());
    fs::write(&first_path, &b2)?;
    fs::write(&second_path, &b1)?;
    assert!(Overlay::recover(root, &base.sha256, &latest).is_err());
    fs::write(&first_path, b1)?;
    fs::write(&second_path, &b2[..b2.len() - 1])?;
    assert!(Overlay::recover(root, &base.sha256, &latest).is_err());
    fs::remove_file(&second_path)?;
    fs::write(gate.witness.join("latest"), previous)?;
    assert!(Overlay::recover(root, &base.sha256, &latest).is_err());
    assert_eq!(Overlay::open(root)?.cursor, initial);
    Ok(())
}
