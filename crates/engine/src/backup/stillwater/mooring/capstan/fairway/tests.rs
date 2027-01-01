use super::super::super::{provision, put};
use super::*;
use crate::CommitRequest;
use std::os::unix::fs::FileExt;

fn seed(root: &Path) -> Result<Report> {
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![put("seed", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(source)?;
    Ok(base)
}

#[test]
fn all_orders_check_both_layers_and_original_replies() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = seed(root)?;
    let mut modes = vec![];
    for mode in [Mode::Alone, Mode::Full, Mode::Paced] {
        let dir = root.join(format!("{mode:?}"));
        let row = exercise(mode, root, &dir, &base, 32)?;
        assert_eq!(row["head"], 13);
        assert_eq!(row["events"], 25);
        assert_eq!(row["acked"], 12);
        assert_eq!(row["pending"], 13);
        assert_eq!(row["clock"]["file_syncs"], 96);
        assert_eq!(row["clock"]["dir_syncs"], 32);
        assert_eq!(row["sealed_at"], 16);
        assert_eq!(row["replayed"], 2);
        assert_eq!(row["combined_met"], false);
        if mode == Mode::Alone {
            assert_eq!(row["extra_switch"], true);
            assert_eq!(row["switch_n"], 32);
        }
        assert!(!dir.join("source").exists() && !dir.join("prefix").exists());
        assert_eq!(verify(&dir.join("replacement"), Default::default())?, base);
        let selected = Selection::read(&dir)?;
        let seal = selected.seal.ok_or(BAD)?;
        assert_eq!(seal.anchor.n, 16);
        let mut wrong = seal.anchor.clone();
        wrong.hash = base.sha256.clone();
        assert!(Pair::recover_from(&dir, &base.sha256, &selected.tip, Some(&wrong)).is_err());
        let suffix = Overlay::open(&dir)?;
        assert_eq!(suffix.cursor, selected.tip);
        suffix.check_origin(&seal.anchor)?;
        drop(suffix);
        fs::remove_dir_all(dir.join("working"))?;
        let path = dir.join("sealed/overlay");
        let damaged = fs::OpenOptions::new().write(true).read(true).open(path)?;
        let mut byte = [0u8];
        damaged.read_exact_at(&mut byte, 15)?;
        damaged.write_all_at(&[byte[0] ^ 1], 15)?;
        damaged.sync_all()?;
        assert!(selection::reopen(&dir, &seal).is_err());
        modes.push(json!({
            "mode":row["mode"],"head":row["head"],"events":row["events"],
            "folds":row["clock"]["folds"],"replayed":row["replayed"],
            "prefix_rows":row["prefix_rows"],"suffix_rows":row["suffix_rows"],
        }));
    }
    println!(
        "\nQOREDB_FAIRWAY {}",
        json!({
            "schema":"qoredb-labs/fairway/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "offers":32,"boundary":16,"modes":modes
        })
    );
    Ok(())
}

#[test]
fn unselected_receiver_can_disappear_after_the_split() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = seed(root)?;
    let source = root.join("source");
    let package = root.join("protected");
    restore(&package, &source, Default::default())?;
    let mut db = Store::open(&source, CACHE)?;
    let old = db.pin(Some(0))?;
    let (mut gate, pair) = Arm::Slots.init(root, &base.sha256)?;
    let (sender, closed) = mpsc::channel();
    let ready = Arc::new(Ready::default());
    let mut r = Rotation::new(root, gate.tip.clone(), 16, sender, ready.clone())?;
    let offers = Offers {
        count: 32,
        start: None,
        rotation: Some(&mut r),
    };
    Arm::Slots.run(&mut db, old, offers, &mut gate, root, pair.as_ref())?;
    let info = db.info()?;
    let status = db.subscriber(LANE)?.status()?;
    let anchor = closed.recv().map_err(|_| BAD)?;
    selection::seal(root, anchor, &ready)?;
    let (start, when) = mpsc::channel();
    start.send(Instant::now()).unwrap();
    replacement(Mode::Full, root, root, &base, when, &ready, Flush::End)?;
    drop(pair);
    drop(r);
    drop(db);
    for name in ["source", "replacement", "sealed"] {
        fs::remove_dir_all(root.join(name))?;
    }
    let selected = Selection::read(root)?;
    assert!(selected.seal.is_none());
    let prefix = Overlay::open(&root.join("prefix"))?;
    let (suffix, debt) =
        Pair::recover_from(root, &base.sha256, &selected.tip, Some(&prefix.cursor))?;
    assert_eq!(debt, 2);
    let target = root.join("fallback");
    restore(&package, &target, Default::default())?;
    prefix.materialize(&target)?;
    suffix.materialize(&target)?;
    let mut recovered = Store::open(&target, CACHE)?;
    recovery::reconcile(&mut recovered, &base, info, status, &gate.replies)
}

#[test]
fn failed_selector_keeps_last_durable_reply() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = seed(root)?;
    let source = root.join("source");
    restore(&root.join("protected"), &source, Default::default())?;
    let mut db = Store::open(&source, CACHE)?;
    let old = db.pin(Some(0))?;
    let (mut gate, pair) = Arm::Slots.init(root, &base.sha256)?;
    let pair = pair.unwrap();
    let mut rotation = Rotation::new(root, gate.tip.clone(), 8, mpsc::channel().0, Arc::default())?;
    let (first, _) = gate.measured(&mut db, old, 16, 0, |_, t, b, m, p| {
        pair.persist(t, b, m, p)?;
        rotation.retain(t, p)
    })?;
    fs::write(root.join("selection/unpublished"), b"orphan")?;
    assert!(
        gate.measured(&mut db, old, 16, 0, |_, t, b, m, p| {
            pair.persist(t, b, m, p)?;
            rotation.retain(t, p)
        })
        .is_err()
    );
    assert!(db.outcome("mooring/2")?.is_some());
    assert_eq!(Selection::read(root)?.tip, first);
    assert_eq!(gate.tip, first);
    assert_eq!(gate.replies.len(), 1);
    assert!(matches!(
        gate.submit(&mut db, old, 16, 0),
        Err(crate::Error::NeedsRecovery)
    ));
    Ok(())
}

#[test]
fn neither_half_can_authorize_the_replacement() -> Result<()> {
    for layer_first in [true, false] {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let tip = |n| Tip {
            n,
            base: digest(b"base"),
            hash: digest(&[n as u8]),
        };
        let ready = Arc::new(Ready::default());
        let mut r = Rotation::new(dir, tip(0), 1, mpsc::channel().0, ready.clone())?;
        let publish = |r: &mut Rotation, n| r.retain(&tip(n), &mut Phases::default());
        publish(&mut r, 1)?;
        let index = Overlay::new(&dir.join("prefix"), tip(1))?;
        drop(index);
        for give_layer in [layer_first, !layer_first] {
            if give_layer {
                selection::seal(dir, tip(1), &ready)?;
            } else {
                ready.package.set(Instant::now()).unwrap();
            }
            let n = if give_layer == layer_first { 2 } else { 3 };
            publish(&mut r, n)?;
            let current = Selection::read(dir)?;
            assert_eq!(current.tip.n, n);
            assert_eq!(current.seal.is_some(), n == 3);
        }
        assert!(publish(&mut r, 2).is_err());
        assert_eq!(Selection::read(dir)?.tip, tip(3));
        assert_eq!(r.switched.unwrap().1, 3);
    }
    Ok(())
}
