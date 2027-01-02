use super::super::{Publisher, Tip};
use super::*;
use crate::backup::restore;
use crate::backup::stillwater::mooring::{
    CACHE, LANE, Reply,
    archive::{Overlay, prepare},
    capstan::fairway::catamaran,
    provision, put,
};
use crate::{CommitRequest, Store};
use serde_json::{Value, json};
use std::{cell::Cell, process::Command};

thread_local! {
    static STOP: Cell<Option<u8>> = const { Cell::new(None) };
}

// Force each ordering of the same two independent writes. The normal
// post-join exit below exercises the concurrent path.
pub(super) fn interrupt(pair: &Mirrors, frame: &Frame) -> Result<()> {
    let Some(mode) = STOP.take() else {
        return Ok(());
    };
    match mode {
        0 => (),
        1 => {
            pair.local.write(frame)?;
        }
        2 => {
            pair.retained.write(frame)?;
        }
        3 => {
            pair.retained
                .file
                .write_all_at(&frame.bytes, frame.serial % 2 * BANK)?;
        }
        4 => {
            pair.retained
                .file
                .write_all_at(&frame.bytes[..HEADER], frame.serial % 2 * BANK)?;
            pair.retained.file.sync_all()?;
        }
        5 => return Err(Error::Storage("injected pre-write failure".into())),
        _ => return Err(BAD),
    }
    std::process::exit(80 + i32::from(mode))
}

fn initial(base: &str) -> Tip {
    Tip {
        n: 0,
        base: base.to_owned(),
        hash: base.to_owned(),
    }
}

fn oracle(db: &mut Store, n: u64) -> Result<Value> {
    let cut = db.pin(None)?;
    let sub = db.subscriber(LANE)?;
    let status = sub.status()?;
    let mut outcomes = vec![];
    for pos in 1..=16 {
        outcomes.push(db.outcome(&format!("mooring/{pos}"))?);
    }
    let pending = status
        .pending_through
        .map(|_| sub.poll(Default::default()))
        .transpose()?;
    Ok(
        json!({"n":n,"info":db.info()?,"feed":db.feed(cut,0,Default::default())?.items,
        "status":status,"pending":pending,"outcomes":outcomes}),
    )
}

fn child(dir: &Path, target: u64, mode: u8) -> Result<()> {
    ensure(
        dir.canonicalize()? == dir && fs::read(dir.join("trial"))? == b"private twin",
        BAD,
    )?;
    let source = dir.join("source");
    let base = restore(&dir.join("protected"), &source, Default::default())?;
    let (mut db, _) = catamaran::open(&source)?;
    let old = db.pin(Some(0))?;
    let mut tip = initial(&base.sha256);
    let mut publication = Publisher::twin(dir, tip.clone())?;
    let mut index = Overlay::new(dir, tip.clone())?;
    let mut replies = Vec::new();
    for width in [4, 1, 2, 1, 4, 1, 2, 1] {
        let end = tip.n + width;
        if end == target {
            fs::write(dir.join("before"), oracle(&mut db, tip.n)?.to_string())?;
        }
        let mut group = vec![];
        for _ in 0..width {
            let (img, reply, _) = prepare(&mut db, old, 16, &tip, &replies)?;
            tip = img.tip.clone();
            replies.push(reply);
            group.push(img);
        }
        if end == target {
            fs::write(dir.join("after"), oracle(&mut db, end)?.to_string())?;
            if mode < 5 {
                STOP.set(Some(mode));
            }
        }
        let mut bill = Phases::default();
        publication.publish(index.cursor.n, &group, None, &mut bill, |_| {})?;
        ensure((bill.file_calls, bill.dir_calls) == (2, 0), BAD)?;
        if end == target && mode == 5 {
            std::process::exit(85);
        }
        fs::write(dir.join("released"), end.to_le_bytes())?;
        if end == target && mode == 6 {
            std::process::exit(86);
        }
        if end <= target - 4 {
            index.apply_group(&group)?;
        }
    }
    Err(BAD)
}

#[test]
#[ignore = "child for mirrored publication interruption"]
fn paired_writer() -> Result<()> {
    let dir = PathBuf::from(std::env::var_os("QOREDB_TWIN_EXIT_DIR").ok_or(BAD)?);
    let target = std::env::var("QOREDB_TWIN_TARGET")
        .unwrap()
        .parse()
        .unwrap();
    let mode = std::env::var("QOREDB_TWIN_STAGE").unwrap().parse().unwrap();
    child(&dir, target, mode)
}

#[test]
fn only_the_retained_chain_selects_after_writer_loss() -> Result<()> {
    for (target, prior) in [(12u64, 8u64), (15, 13), (16, 15)] {
        for mode in 0u8..=6 {
            let temp = tempfile::tempdir()?;
            let dir = temp.path().canonicalize()?;
            fs::write(dir.join("trial"), b"private twin")?;
            let source = dir.join("source");
            let mut db = Store::create(&source, CACHE)?;
            db.commit(&CommitRequest {
                request_id: "seed".into(),
                mutations: vec![put("seed", 0)],
            })?;
            let info = db.info()?;
            drop(db);
            let report = provision(&dir, info)?;
            fs::remove_dir_all(&source)?;
            let run = Command::new(std::env::current_exe()?)
                .args([
                    "--ignored",
                    "--exact",
                    &format!(
                        "{}::paired_writer",
                        module_path!().split_once("::").unwrap().1
                    ),
                ])
                .env("QOREDB_TWIN_EXIT_DIR", &dir)
                .env("QOREDB_TWIN_TARGET", target.to_string())
                .env("QOREDB_TWIN_STAGE", mode.to_string())
                .output()?;
            assert_eq!(run.status.code(), Some(80 + i32::from(mode)), "{run:?}");
            let released = u64::from_le_bytes(fs::read(dir.join("released"))?.try_into().unwrap());
            assert_eq!(released, if mode == 6 { target } else { prior });
            let local = Window::local(&source)?;
            assert_eq!(
                local.selected.tip.n,
                if matches!(mode, 1 | 5 | 6) {
                    target
                } else {
                    prior
                }
            );
            fs::remove_dir_all(&source)?;
            if mode == 4 {
                assert!(Window::recover(&dir, true).is_err());
                continue;
            }
            let selected = Window::recover(&dir, true)?;
            let choose_new = matches!(mode, 2 | 3 | 5 | 6);
            let chosen = if choose_new { target } else { prior };
            assert!(chosen >= released);
            assert_eq!(selected.selected.tip.n, chosen);
            assert_eq!(selected.selected.tip.base, report.sha256);
            let mut index = Overlay::open(&dir)?;
            assert!(selected.apply(&mut index)? <= 8);
            let dest = dir.join("recovered");
            assert_eq!(
                restore(&dir.join("protected"), &dest, Default::default())?,
                report
            );
            index.materialize(&dest)?;
            let mut db = Store::open(dest, CACHE)?;
            let got = oracle(&mut db, chosen)?;
            let path = dir.join(if choose_new { "after" } else { "before" });
            let expected: Value = serde_json::from_slice(&fs::read(path)?).unwrap();
            assert_eq!(got, expected);
            for slot in 1..=chosen {
                if matches!(slot % 8, 5 | 6) || slot == 16 {
                    continue;
                }
                let out = db.outcome(&format!("mooring/{slot}"))?.ok_or(BAD)?;
                let cut = db.pin(out.base)?;
                let req = crate::TransactionRequest {
                    request_id: out.request_id.clone(),
                    conditions: vec![crate::Condition::Head {}],
                    mutations: if matches!(slot % 8, 0 | 2) {
                        vec![]
                    } else {
                        vec![
                            put("current", slot),
                            put(&format!("lane/{}", slot % 17), slot),
                        ]
                    },
                };
                assert_eq!(db.transact(cut, &req)?, out);
            }
            assert_eq!(oracle(&mut db, chosen)?, expected);
        }
    }
    Ok(())
}

#[test]
fn reject_missing_damaged_or_disconnected_predecessors() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let source = dir.join("source");
    fs::create_dir(&source)?;
    let tip = initial(&digest(b"base"));
    let mut publisher = Publisher::twin(dir, tip)?;
    assert!(recover(&dir.join("selection")).is_err());
    assert!(exclusive(&dir.join("selection")).is_err());
    let mirrors = publisher.mirrors.as_ref().unwrap();
    let good = &mirrors.expected;
    let swapped = Frame::encode(1, ZERO, good.payload())?;
    mirrors.retained.write(&swapped)?;
    assert!(mirrors.current().is_err());
    mirrors.retained.write(good)?;
    let file = &mirrors.retained.file;
    file.write_all_at(b"broken", 0)?;
    assert!(mirrors.current().is_err());
    assert!(
        publisher
            .publish(0, &[], None, &mut Phases::default(), |_| {})
            .is_err()
    );
    assert!(matches!(
        publisher.publish(0, &[], None, &mut Phases::default(), |_| {}),
        Err(Error::NeedsRecovery)
    ));
    drop(publisher);
    assert!(Window::recover(dir, true).is_err());
    fs::remove_file(dir.join("selection/banks"))?;
    assert!(Window::recover(dir, true).is_err());
    Ok(())
}

#[test]
fn a_ninth_position_cannot_advance_the_prefix() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let mut db = Store::create(dir.join("source"), CACHE)?;
    db.subscribe(LANE, 0)?;
    let old = db.pin(None)?;
    let mut tip = initial(&digest(b"base"));
    let mut writer = Publisher::twin(dir, tip.clone())?;
    let mut replies: Vec<Reply> = vec![];
    for width in [4, 1, 2, 1, 4] {
        let mut group = vec![];
        for _ in 0..width {
            let (image, reply, _) = prepare(&mut db, old, 16, &tip, &replies)?;
            replies.push(reply);
            tip = image.tip.clone();
            group.push(image);
        }
        let mut bill = Phases::default();
        if tip.n == 12 {
            assert!(matches!(
                writer.publish(0, &group, None, &mut bill, |_| {}),
                Err(Error::Limit(_))
            ));
            break;
        }
        writer.publish(0, &group, None, &mut bill, |_| {})?;
    }
    drop(writer);
    assert_eq!(Window::recover(dir, true)?.selected.tip.n, 8);
    Ok(())
}

#[test]
fn a_failed_round_fences_the_writer_and_a_previous_bank_cannot_win_live() -> Result<()> {
    for restore_old in [false, true] {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let mut db = Store::create(dir.join("source"), CACHE)?;
        db.subscribe(LANE, 0)?;
        let old = db.pin(None)?;
        let mut tip = initial(&digest(b"base"));
        let mut writer = Publisher::twin(dir, tip.clone())?;
        let mut group = vec![];
        for _ in 0..4 {
            let (image, _, _) = prepare(&mut db, old, 16, &tip, &[])?;
            tip = image.tip.clone();
            group.push(image);
        }
        let path = dir.join("selection/banks");
        let genesis = Frame::read(&File::open(&path)?, 0)?;
        let mut bill = Phases::default();
        if restore_old {
            writer.publish(0, &group, None, &mut bill, |_| {})?;
            let current = writer.mirrors.as_ref().unwrap();
            current.retained.write(&genesis)?;
            // A complete rollback to genesis is self-consistent on that
            // file alone. The live expected commitment must still reject it.
            assert_eq!(current.retained.current()?.0.serial, 1);
            assert!(matches!(current.current(), Err(Error::NeedsRecovery)));
        } else {
            STOP.set(Some(5));
            assert!(matches!(
                writer.publish(0, &group, None, &mut bill, |_| {}),
                Err(Error::Storage(_))
            ));
            assert_eq!(bill.file_calls, 0);
        }
        assert!(matches!(
            writer.publish(0, &group, None, &mut bill, |_| {}),
            Err(Error::NeedsRecovery)
        ));
        drop(writer);
        assert_eq!(Window::recover(dir, true)?.selected.tip.n, 0);
        assert_eq!(
            Window::local(&dir.join("source"))?.selected.tip.n,
            if restore_old { 4 } else { 0 }
        );
    }
    Ok(())
}
