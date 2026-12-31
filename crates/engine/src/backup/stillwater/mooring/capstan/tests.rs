use super::super::{CACHE, provision};
use super::*;
use crate::{
    CommitRequest, Store,
    backup::{BackupOptions, restore},
};
use serde_json::json;
use std::fs;

#[test]
fn charge_overlapping_or_disjoint_waits_once() {
    let origin = Instant::now();
    let at = |i| origin + Duration::from_millis(i);
    for (start, end, other, finish, want) in [
        (0, 4, 1, 3, 4),
        (1, 4, 0, 2, 4),
        (1, 4, 6, 8, 5),
        (1, 4, 1, 4, 3),
        (1, 4, 4, 5, 4),
    ] {
        assert_eq!(
            union(at(start), at(end), at(other), at(finish)),
            Duration::from_millis(want)
        );
    }
}

#[test]
fn a_failed_publication_halts_the_owner_without_losing_the_prior_reply() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = setup(root)?;
    let dir = root.join("source");
    restore(&root.join("protected"), &dir, BackupOptions::default())?;
    let mut db = Store::open(&dir, CACHE)?;
    let old = db.pin(Some(0))?;
    let (mut gate, pair) = Arm::Slots.init(root, &base.sha256)?;
    let mut pair = pair.unwrap();
    drop(Overlay::new(root, gate.tip.clone())?);
    let (prior, _) = gate.measured(&mut db, old, 16, 0, |_, t, v, m, p| {
        pair.persist(t, v, m, p)
    })?;
    pair.marker = Bank::open(&gate.witness, MARK, false)?;
    assert!(
        gate.measured(&mut db, old, 16, 0, |_, t, v, m, p| pair
            .persist(t, v, m, p))
            .is_err()
    );
    assert!(db.outcome("mooring/2")?.is_some());
    assert_eq!(gate.tip, prior);
    assert_eq!(gate.replies.len(), 1);
    assert!(matches!(
        gate.submit(&mut db, old, 16, 0),
        Err(Error::NeedsRecovery)
    ));
    drop(db);
    drop(pair);
    let (index, debt) = Pair::recover(root, &base.sha256, &prior)?;
    assert_eq!(debt, 1);
    drop(index);
    assert_eq!(Pair::recover(root, &base.sha256, &prior)?.1, 0);
    Ok(())
}

fn setup(root: &Path) -> Result<crate::backup::Report> {
    let mut db = Store::create(root.join("source"), CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![super::super::put("seed", 1)],
    })?;
    let before = db.info()?;
    drop(db);
    let report = provision(root, before)?;
    fs::remove_dir_all(root.join("source"))?;
    Ok(report)
}

#[test]
fn matched_recovery_and_marker() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let report = setup(root)?;
    let count = 24;
    let mut rows = vec![];
    for arm in [Arm::Ordinary, Arm::Files, Arm::Slots] {
        let result = study::exercise(arm, root, &root.join(format!("{arm:?}")), &report, count)?;
        assert_eq!(result["head"], 10);
        assert_eq!(result["events"], 19);
        assert_eq!(result["acked"], 9);
        assert_eq!(result["pending"], 10);
        rows.push(json!({"arm":result["arm"],"head":result["head"],
            "file_syncs":result["clock"]["file_syncs"],"dir_syncs":result["clock"]["dir_syncs"],
            "replayed":result["replayed"],"folds":result["clock"]["folds"]}));
    }
    println!(
        "\nQOREDB_CAPSTAN {}",
        json!({
            "schema":"qoredb-labs/capstan/v1","protocol_sha256":digest(PLAN),"synthetic":true,
            "hardware_timing":false,"promotion":false,"qualification_evidence":false,
            "deployment_authorized":false,"offers":count,"arms":rows,"slots":SLOTS
        })
    );
    Ok(())
}

#[test]
fn never_overwrite_the_oldest_required_slot() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = setup(root)?;
    let dir = root.join("source");
    restore(&root.join("protected"), &dir, BackupOptions::default())?;
    let mut db = Store::open(&dir, CACHE)?;
    let old = db.pin(Some(0))?;
    let (mut gate, pair) = Arm::Slots.init(root, &base.sha256)?;
    let pair = pair.unwrap();
    let mut index = Overlay::new(root, gate.tip.clone())?;
    for i in 1..=35 {
        let (tip, _) = gate.measured(&mut db, old, 40, index.cursor.n, |_, t, v, m, p| {
            pair.persist(t, v, m, p)
        })?;
        if i <= 27 {
            index.apply_image(&pair.fetch(&tip)?, &tip, false)?;
        }
    }
    let before = db.info()?;
    let rejected = gate.measured(
        &mut db,
        old,
        40,
        index.cursor.n,
        |_, _, _, _, _| unreachable!(),
    );
    assert!(matches!(rejected, Err(Error::Limit(_))));
    assert_eq!(db.info()?, before);
    assert_eq!(gate.tip.n, 35);
    drop(index);
    // A torn future body in the ninth cell cannot damage records 28..35.
    pair.body.file.write_all_at(&[9; 5], pair.body.offset(36))?;
    pair.body.file.sync_all()?;
    let (index, debt) = Pair::recover(root, &base.sha256, &gate.tip)?;
    assert_eq!(debt, 8);
    assert_eq!(index.cursor, gate.tip);
    Ok(())
}

#[test]
fn refuse_missing_half_and_stale_slot_at_equal_business_head() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = setup(root)?;
    let dir = root.join("source");
    restore(&root.join("protected"), &dir, BackupOptions::default())?;
    let mut db = Store::open(&dir, CACHE)?;
    let old = db.pin(Some(0))?;
    let (mut gate, pair) = Arm::Slots.init(root, &base.sha256)?;
    let pair = pair.unwrap();
    drop(Overlay::new(root, gate.tip.clone())?);
    let (one, _) = gate.measured(&mut db, old, 16, 0, |_, t, v, m, p| {
        pair.persist(t, v, m, p)
    })?;
    let info = db.info()?;
    let (two, _) = gate.measured(&mut db, old, 16, 0, |_, t, v, m, p| {
        pair.persist(t, v, m, p)
    })?;
    assert_eq!(info, db.info()?);
    let fail = || {
        assert!(Pair::recover(root, &base.sha256, &two).is_err());
        assert_eq!(Overlay::open(root).unwrap().cursor.n, 0);
    };
    let marker = pair.marker.read(2)?;
    let body = pair.body.read(2)?;
    pair.marker
        .file
        .write_all_at(&[0; HEADER], pair.marker.offset(2))?;
    pair.marker.file.sync_all()?;
    fail();
    pair.marker.store(2, &marker)?;
    pair.body.store(2, &[0; 9])?;
    fail();
    pair.body.store(2, &pair.fetch(&one)?)?;
    pair.marker.store(2, &pair.marker.read(1)?)?;
    fail();
    pair.body.store(2, &body)?;
    fail();
    pair.marker.store(2, &marker)?;
    pair.body
        .file
        .write_all_at(&[0xff; 4], pair.body.offset(1) + 8)?;
    fail();
    pair.body.file.set_len(BODY as u64)?;
    fail();
    Ok(())
}
