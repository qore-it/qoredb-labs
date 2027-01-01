use super::*;
use crate::{CommitRequest, Error, backup::restore};

fn seed(root: &Path) -> Result<Report> {
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![put("key", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    let base = provision(root, info)?;
    fs::remove_dir_all(source)?;
    Ok(base)
}

#[test]
fn all_variants_restore_after_retiring_the_first_layer() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = seed(root)?;
    let mut rows = vec![];
    for variant in [Variant::Fairway, Variant::Single, Variant::Pair] {
        let dir = root.join(format!("{variant:?}"));
        let row = super::super::exercise_as(Mode::Paced, root, &dir, &base, 32, variant)?;
        let groups = if variant == Variant::Pair { 20 } else { 32 };
        let files = if variant == Variant::Fairway {
            96
        } else {
            groups
        };
        assert_eq!(row["head"], 13);
        assert_eq!(row["events"], 25);
        assert_eq!(row["acked"], 12);
        assert_eq!(row["pending"], 13);
        assert_eq!(row["clock"]["file_syncs"], files);
        assert_eq!(row["clock"]["dir_syncs"], groups);
        assert_eq!(row["clock"]["folds"], 30);
        assert_eq!(row["replayed"], 2);
        assert_eq!(row["publications"], groups);
        assert_eq!(row["combined_met"], false);
        if variant != Variant::Fairway {
            let w = Window::read(&dir)?;
            assert_eq!(w.selected.tip.n, 32);
            assert_eq!(w.selected.seal.ok_or(BAD)?.anchor.n, 16);
            assert!(w.images.len() >= 2 && w.images.len() <= 8);
            assert!(!dir.join("queue").exists() && !dir.join("witness").exists());
            assert!(row["copied_forward_bytes"].as_u64().unwrap() > 0);
        }
        rows.push(json!({"variant":row["variant"],"files":files,"directories":groups,
            "pairs":row["pairs"],"head":row["head"],"events":row["events"],"replayed":row["replayed"]}));
    }
    println!(
        "\nQOREDB_BASIN {}",
        json!({
            "schema":"qoredb-labs/basin/v1","protocol_sha256":digest(PLAN),
            "synthetic":true,"promotion":false,"hardware_timing":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "offers":32,"variants":rows,"limit":LIMIT
        })
    );
    Ok(())
}

#[test]
fn mixed_folds_keep_the_exact_unapplied_chain() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let base = seed(dir)?;
    let path = dir.join("source");
    restore(&dir.join("protected"), &path, Default::default())?;
    let mut db = Store::open(path, CACHE)?;
    let old = db.pin(Some(0))?;
    let gate = Gate::detached(dir, &base.sha256);
    let first = gate.tip;
    let mut writer = Publisher::create(dir, first.clone())?;
    let mut replies = vec![];
    let mut pending = vec![];
    let mut all = vec![];
    let mut prior = first.clone();
    for n in 1..=8 {
        let (image, reply, _) = prepare(&mut db, old, 16, &prior, &replies)?;
        prior = image.tip.clone();
        if n == 6 {
            assert!(matches!(replies.last(), Some(Reply::Offered(_))));
        }
        pending.push(reply);
        all.push(image);
        if matches!(n, 1 | 3 | 6) {
            continue;
        }
        let size = if matches!(n, 2 | 4 | 7) { 2 } else { 1 };
        writer.publish(
            0,
            &all[all.len() - size..],
            None,
            &mut Phases::default(),
            |_| {},
        )?;
        replies.append(&mut pending);
    }
    let w = Window::read(dir)?;
    assert_eq!(w.images.len(), 8);
    for done in 0..=8 {
        let work = dir.join(format!("at-{done}"));
        fs::create_dir(&work)?;
        let mut index = Overlay::new(&work, first.clone())?;
        for img in &all[..done] {
            index.apply_image(&img.body, &img.tip, false)?;
        }
        assert_eq!(w.apply(&mut index)?, 8 - done as u64);
        assert_eq!(w.apply(&mut index)?, 0);
        assert_eq!(index.cursor, prior);
    }
    assert!(room(8, 0, 1).is_err());
    assert!(room(8, 1, 2).is_err());
    assert_eq!(room(8, 2, 2)?, 8);
    assert!(db.outcome("mooring/9")?.is_none());
    let bytes = fs::read(dir.join("selection/latest"))?;
    assert!(matches!(
        writer.publish(0, &all[..1], None, &mut Phases::default(), |_| {}),
        Err(Error::Limit(_))
    ));
    assert_eq!(fs::read(dir.join("selection/latest"))?, bytes);
    Ok(())
}

#[test]
fn charge_groups_once_and_include_formation_in_scheduled_latency() {
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let trace = Trace::slots(
        vec![
            (2, at(16), at(39), Phases::default()),
            (2, at(48), at(62), Phases::default()),
        ],
        vec![],
        2,
        t,
    );
    assert_eq!(trace.queued(2), (0, 2));
    assert_eq!(trace.peak_callers(), (3, 3));
    assert_eq!(trace.service(), Duration::from_millis(37));
    assert_eq!(trace.uncovered_formation(), Duration::from_millis(25));
    let report = trace.report(t, at(61));
    assert_eq!(report["scheduled_p99_us"], 39000);
    assert_eq!(report["issued_p99_us"], 23000);
    assert_eq!(report["service_us"], 37000);
    assert_eq!(report["replies"], 4);
}

#[test]
fn the_old_selection_survives_either_half_and_a_failed_switch() -> Result<()> {
    use super::super::selection::{self, Ready};
    use std::sync::Arc;
    for layer_first in [false, true] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let base = seed(root)?;
        let source = root.join("source");
        restore(&root.join("protected"), &source, Default::default())?;
        let mut db = Store::open(source, CACHE)?;
        let old = db.pin(Some(0))?;
        let mut gate = Gate::detached(root, &base.sha256);
        let owner = Publisher::create(root, gate.tip.clone())?;
        let ready = Arc::new(Ready::default());
        let mut r = Rotation::setup(
            root,
            gate.tip.clone(),
            8,
            mpsc::channel().0,
            ready.clone(),
            Some(owner),
        )?;
        let mut index = Overlay::new(&root.join("prefix"), gate.tip.clone())?;
        let mut anchor = None;
        for n in 1..=12 {
            if n == 9 || n == 11 {
                if (n == 9) == layer_first {
                    selection::seal(root, anchor.clone().ok_or(BAD)?, &ready)?;
                } else {
                    let (send, start) = mpsc::channel();
                    send.send(Instant::now()).unwrap();
                    super::super::replacement(
                        Mode::Full,
                        root,
                        root,
                        &base,
                        start,
                        &ready,
                        super::super::Flush::End,
                    )?;
                }
            }
            let (image, reply, mut bill) = prepare(&mut db, old, 16, &gate.tip, &gate.replies)?;
            if n == 11 && layer_first {
                fs::write(root.join("selection/pending"), b"blocked")?;
            }
            let result = r.advance(
                &image.tip,
                index.cursor.n,
                std::slice::from_ref(&image),
                &mut bill,
            );
            let selected = Window::read(root)?;
            if n == 11 && layer_first {
                assert!(result.is_err());
                assert!(selected.selected.seal.is_none());
                assert_eq!(selected.selected.tip, gate.tip);
                assert_eq!(gate.replies.len(), 10);
                assert!(r.switched.is_none());
                break;
            }
            result?;
            assert_eq!(selected.selected.seal.is_some(), n >= 11);
            assert_eq!(selected.selected.tip, image.tip);
            index.apply_image(&image.body, &image.tip, false)?;
            gate.tip = image.tip;
            gate.replies.push(reply);
            if n == 8 {
                anchor = Some(gate.tip.clone());
                index = Overlay::new(root, gate.tip.clone())?;
            }
        }
        if !layer_first {
            assert_eq!(r.switched.ok_or(BAD)?.1, 11);
            let seal = Window::read(root)?.selected.seal.ok_or(BAD)?;
            index.check_origin(&seal.anchor)?;
            let mut stale = seal.anchor;
            stale.n -= 1;
            assert!(index.check_origin(&stale).is_err());
        }
    }
    Ok(())
}
