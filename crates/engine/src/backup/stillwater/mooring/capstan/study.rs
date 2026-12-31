use super::super::super::scratch;
use super::super::{
    BAD, CACHE,
    archive::{Overlay, Tip},
    compare_replies, digest, ensure, provision,
};
use super::{Arm, BODY, HEADER, MARK, PLAN, Pair, SLOTS};
use crate::{
    Result, Store, StoreInfo,
    backup::{BackupOptions, Report, restore, verify},
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const ARMS: [Arm; 5] = [
    Arm::Ordinary,
    Arm::Files,
    Arm::Slots,
    Arm::Slots,
    Arm::Files,
];

// A positive observation distinguishes an actual partial transfer from
// time spent opening or checking a completed package.
pub(super) fn partial_bytes(parent: &Path) -> Result<Option<u64>> {
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(".incoming.qoredb-restore-")
        {
            match entry.path().join("store.qdb.partial").metadata() {
                Ok(m) => return Ok(Some(m.len())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(None)
}

pub(super) fn exercise(
    arm: Arm,
    root: &Path,
    dir: &Path,
    base: &Report,
    count: u64,
) -> Result<Value> {
    fs::create_dir(dir)?;
    let package = root.join("protected");
    let source = dir.join("source");
    let incoming = dir.join("incoming");
    let start = Instant::now();
    ensure(
        restore(&package, &source, BackupOptions::default())? == *base,
        BAD,
    )?;
    let seed_us = start.elapsed().as_micros();
    let mut db = Store::open(&source, CACHE)?;
    ensure(db.info()? == base.store, BAD)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let at = Instant::now();
    let (mut gate, pair) = arm.init(dir, &base.sha256)?;
    let setup_us = at.elapsed().as_micros();
    let (report, info, status, partial) = thread::scope(|scope| -> Result<_> {
        let (tx, rx) = mpsc::channel();
        let (input, target) = (&package, &incoming);
        let copying = scope.spawn(move || -> Result<Instant> {
            tx.send(Instant::now()).map_err(|_| BAD)?;
            let output = restore(input, target, BackupOptions::default())?;
            let done = Instant::now();
            ensure(output == *base, BAD)?;
            Ok(done)
        });
        let start = rx.recv_timeout(Duration::from_secs(20)).map_err(|_| BAD)?;
        let trace = arm.run(
            &mut db,
            old,
            super::pace::Offers {
                count,
                start: None,
                rotation: None,
            },
            &mut gate,
            dir,
            pair.as_ref(),
        )?;
        let info = db.info()?;
        let status = db.subscriber(super::super::LANE)?.status()?;
        let partial = if arm == Arm::Ordinary {
            compare_replies(&mut db, base.store, &gate.replies)?;
            drop(db);
            None
        } else {
            ensure(gate.tip.n == count, BAD)?;
            scratch::record(dir, "retained.json", &json!(gate.tip));
            drop(db);
            fs::remove_dir_all(&source)?;
            partial_bytes(dir)?
        };
        let finish = copying.join().unwrap()?;
        Ok((trace.report(start, finish), info, status, partial))
    })?;
    drop(pair);
    let mut detail = json!({
        "arm":format!("{arm:?}"),"clock":report,"setup_us":setup_us,"seed_us":seed_us,
        "partial_after_loss":partial,
        "loss_mid_copy":partial.is_some_and(|n|n>0 && n<base.physical_bytes),
        "head":info.head,"events":info.events,"logical":info.logical_payload_bytes,
        "acked":status.acknowledged,"pending":status.pending_through,
        "records":gate.bytes,"witness":gate.witness_bytes,
        "extra_headers":if arm==Arm::Slots {2*HEADER as u64*count} else {0},
        "reserved_slots":if arm==Arm::Slots {(BODY+MARK) as u64*SLOTS} else {0}
    });
    if arm == Arm::Ordinary {
        return Ok(detail);
    }
    reconcile(arm, dir, base, &gate, info, status, &mut detail)?;
    Ok(detail)
}

pub(super) fn reconcile(
    arm: Arm,
    dir: &Path,
    base: &Report,
    gate: &super::Gate,
    info: StoreInfo,
    status: crate::SubscriptionStatus,
    detail: &mut Value,
) -> Result<()> {
    let incoming = dir.join("incoming");
    let retained: Tip = serde_json::from_value(scratch::load(dir, "retained.json")).unwrap();
    let recovery = Instant::now();
    let (overlay, unmerged) = match arm {
        Arm::Files => Overlay::recover(dir, &base.sha256, &retained)?,
        Arm::Slots => Pair::recover(dir, &base.sha256, &retained)?,
        Arm::Ordinary => unreachable!(),
    };
    ensure(unmerged == 2, BAD)?;
    let written = overlay.materialize(&incoming)?;
    detail["replayed"] = json!(unmerged);
    detail["overlay_rows"] = json!(written);
    detail["apply_recovery_us"] = json!(recovery.elapsed().as_micros());
    detail["overlay_file"] = json!(dir.join("overlay").metadata()?.len());
    let mut db = Store::open(&incoming, CACHE)?;
    ensure(
        db.info()? == info && db.subscriber(super::super::LANE)?.status()? == status,
        BAD,
    )?;
    compare_replies(&mut db, base.store, &gate.replies)?;
    let page = db.audit_page(
        db.pin(None)?,
        base.store.head,
        crate::PageLimits {
            rows: 256,
            ..Default::default()
        },
    )?;
    ensure(
        page.next.is_none() && page.events as u64 == info.events - base.store.events,
        BAD,
    )?;
    Ok(())
}

pub(super) fn base(root: &Path) -> Result<Report> {
    let prefix: StoreInfo =
        serde_json::from_value(scratch::load(root, "prefix-25000.json")).unwrap();
    ensure(
        prefix.head == scratch::COUNT && prefix.logical_payload_bytes == scratch::BYTES,
        BAD,
    )?;
    ensure(
        json!(prefix.store_id) == scratch::load(root, "genesis.json")["store_id"],
        BAD,
    )?;
    let source = root.join("source");
    let report = provision(root, prefix)?;
    ensure(report.store == prefix, BAD)?;
    scratch::record(root, "base.json", &json!(report));
    fs::remove_dir_all(source)?;
    Ok(report)
}

#[test]
#[ignore = "release-only matched panel on a fresh generated 100 GB history"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_CAPSTAN_ARM")
        .unwrap()
        .parse()
        .unwrap();
    let arm = *ARMS.get(index).ok_or(BAD)?;
    let report = if index == 0 {
        base(&root)?
    } else {
        let previous = scratch::load(&root, &format!("capstan-{}.json", index - 1));
        ensure(
            previous["index"] == index - 1 && previous["protocol"] == digest(PLAN),
            BAD,
        )?;
        let expected: Report = serde_json::from_value(scratch::load(&root, "base.json")).unwrap();
        ensure(previous["base"] == expected.sha256, BAD)?;
        ensure(
            verify(&root.join("protected"), BackupOptions::default())? == expected,
            BAD,
        )?;
        expected
    };
    let dir = root.join(format!("arm-{index}"));
    let mut result = exercise(arm, &root, &dir, &report, 512)?;
    ensure(
        result["head"] == scratch::COUNT + 192 && result["events"] == scratch::COUNT * 4 + 384,
        BAD,
    )?;
    ensure(result["logical"] == scratch::BYTES + 105789, BAD)?;
    result["scratch"] = json!(scratch::check_space(&root));
    result["protocol"] = json!(digest(PLAN));
    result["index"] = json!(index);
    result["base"] = json!(report.sha256);
    scratch::record(&root, &format!("capstan-{index}.json"), &result);
    result.as_object_mut().unwrap().remove("base");
    println!("\nCapstan detail: {result}");
    Ok(())
}
