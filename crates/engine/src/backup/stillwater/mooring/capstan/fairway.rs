//! Rotate the checked recovery generation while the offer clock continues.
mod basin;
mod catamaran;
mod crosswind;
mod recovery;
mod selection;
mod tests;

use super::super::super::scratch;
use super::super::{BAD, CACHE, LANE, digest, ensure};
use super::{
    Arm, Overlay, Pair, Phases, Tip,
    pace::{Offers, PERIOD, Trace},
    sluice::{self, Copy, DEADLINE, Flush, MIN_PROGRESS, MODES, Mode},
    study,
};
use crate::backup::{Report, publish_manifest, restore, verify};
use crate::{Result, Store};
use basin::Variant;
pub(super) use selection::Rotation;
use selection::{Ready, Selection};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/fairway-protocol.md"
));
const COUNT: u64 = 4096;

fn replacement(
    mode: Mode,
    root: &Path,
    dir: &Path,
    base: &Report,
    start: mpsc::Receiver<Instant>,
    ready: &Ready,
    flush: Flush,
) -> Result<Copy> {
    let dest = dir.join("replacement");
    let allowed = start
        .recv_timeout(Duration::from_secs(270))
        .map_err(|_| BAD)?;
    let mut copy =
        sluice::transfer_after(mode, &root.join("protected"), &dest, base, allowed, flush)?;
    // The verified receiver becomes an ordinary closed package, not a serving Store.
    publish_manifest(&dest, base.store, base.physical_bytes, base.sha256.clone())?;
    copy.done = Instant::now();
    ready.package.set(copy.done).map_err(|_| BAD)?;
    Ok(copy)
}

fn measure(
    mode: Mode,
    trace: &Trace,
    count: u64,
    copy: &Copy,
    rotation: &Rotation,
    sealed: (Instant, Duration),
) -> Result<Value> {
    let mut row = sluice::observations(mode, trace, count as usize, copy)?;
    let (start, end) = trace.window();
    let (when, n) = rotation.switched.ok_or(BAD)?;
    let layer = rotation.selected.seal.as_ref().ok_or(BAD)?;
    ensure(
        when >= sealed.0 && when >= copy.done && n > layer.anchor.n,
        BAD,
    )?;
    let in_time = when < end - PERIOD && n < count && rotation.extra.is_none();
    let submitted = copy.writes.through(start + (end - start) / 8);
    let combined = mode != Mode::Alone
        && row["foreground_met"] == true
        && submitted >= MIN_PROGRESS
        && copy.done - start <= DEADLINE
        && in_time;
    let (max, at) = trace.peak_callers();
    let service = trace.service();
    let reserve = max <= 8 && service * 10 <= (end - start) * 9;
    let (extra_time, extra_bytes) = rotation.extra.unwrap_or_default();
    let fields = json!({
        "combined_met":combined,"headroom_met":combined && reserve,
        "max_callers":max,"peak_at_offer":at,"service_ns":service.as_nanos(),
        "uncovered_formation_ns":trace.uncovered_formation().as_nanos(),
        "slowest_issue":trace.slowest(),"copy_gap_us":copy.writes.gap(copy.start,copy.done).as_micros(),
        "blocked_offers":rotation.blocked,"backpressure_us":rotation.wait.as_micros(),
        "selection_us":rotation.selection.as_micros(),"selection_bytes":rotation.bytes,
        "initial_bytes":rotation.initial_bytes,"generation":1,"sealed_at":layer.anchor.n,
        "seal_bytes":layer.bytes,"seal_us":sealed.1.as_micros(),"seal_ns":(sealed.0-start).as_nanos(),
        "switch_n":n,"switch_ns":(when-start).as_nanos(),"extra_switch":rotation.extra.is_some(),
        "extra_switch_us":extra_time.as_micros(),"extra_switch_bytes":extra_bytes,
    });
    row.as_object_mut()
        .ok_or(BAD)?
        .extend(fields.as_object().ok_or(BAD)?.clone());
    Ok(row)
}

fn exercise(mode: Mode, root: &Path, dir: &Path, base: &Report, count: u64) -> Result<Value> {
    exercise_as(mode, root, dir, base, count, Variant::Fairway)
}

fn exercise_as(
    mode: Mode,
    root: &Path,
    dir: &Path,
    base: &Report,
    count: u64,
    variant: Variant,
) -> Result<Value> {
    measured(mode, root, dir, base, count, variant, None)
}

fn measured(
    mode: Mode,
    root: &Path,
    dir: &Path,
    base: &Report,
    count: u64,
    variant: Variant,
    profile: Option<crosswind::Profile>,
) -> Result<Value> {
    ensure(count >= 16 && count.is_multiple_of(8), BAD)?;
    fs::create_dir(dir)?;
    crate::backup::sync_dir(root)?;
    let source = dir.join("source");
    let setup = Instant::now();
    ensure(
        restore(&root.join("protected"), &source, Default::default())? == *base,
        BAD,
    )?;
    let (mut db, usage) = if variant == Variant::Twin {
        let (db, charge) = catamaran::open(&source)?;
        (db, Some(charge))
    } else {
        (Store::open(&source, CACHE)?, None)
    };
    ensure(db.info()? == base.store, BAD)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let (mut gate, pair) = if variant == Variant::Fairway {
        Arm::Slots.init(dir, &base.sha256)?
    } else {
        (super::Gate::detached(dir, &base.sha256), None)
    };
    let ready = Arc::new(Ready::default());
    let (closed, prefix) = mpsc::channel();
    let mut rotation = if variant == Variant::Fairway {
        Rotation::new(dir, gate.tip.clone(), count / 2, closed, ready.clone())?
    } else {
        let publisher = if variant == Variant::Twin {
            basin::Publisher::twin(dir, gate.tip.clone())?
        } else if variant.cohorts() {
            basin::Publisher::create_cohort(dir, gate.tip.clone())?
        } else {
            basin::Publisher::create(dir, gate.tip.clone())?
        };
        Rotation::setup(
            dir,
            gate.tip.clone(),
            count / 2,
            closed,
            ready.clone(),
            Some(publisher),
        )?
    };
    let flush = profile.map_or(Flush::End, |p| p.flush());
    let mut observer = profile
        .map(|p| crosswind::Observer::new(dir, p, count, &db))
        .transpose()?;
    let setup_us = setup.elapsed().as_micros();
    let mut row = thread::scope(|scope| -> Result<Value> {
        let (start, permission) = mpsc::channel();
        let signal = &ready;
        let transfer =
            scope.spawn(move || replacement(mode, root, dir, base, permission, signal, flush));
        let sealing = scope.spawn(move || {
            let anchor = prefix
                .recv_timeout(Duration::from_secs(180))
                .map_err(|_| BAD)?;
            selection::seal(dir, anchor, signal)
        });
        let offers = Offers {
            count,
            start: (mode != Mode::Alone).then(|| start.clone()),
            rotation: Some(&mut rotation),
        };
        let trace = if variant == Variant::Fairway {
            Arm::Slots.run(&mut db, old, offers, &mut gate, dir, pair.as_ref())
        } else {
            basin::run(
                variant,
                &mut db,
                old,
                offers,
                &mut gate,
                dir,
                observer.as_mut(),
            )
        }
        .inspect_err(|e| {
            eprintln!(
                "{variant:?} stopped after {} selected replies: {e}",
                gate.tip.n
            )
        })?;
        let remaining = trace.window().1.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            thread::sleep(remaining);
        }
        if mode == Mode::Alone {
            start.send(trace.window().1).map_err(|_| BAD)?;
        }
        let copy = transfer.join().unwrap()?;
        let sealed = sealing.join().unwrap()?;
        rotation.finish(&gate.tip)?;
        let mut row = measure(mode, &trace, count, &copy, &rotation, sealed)?;
        if let Some(host) = observer {
            host.finish(&trace, &copy, dir, &mut row)?;
        }
        if variant.catamaran() {
            catamaran::save(dir, &mut row, &trace, &rotation)?;
        }
        Ok(row)
    })?;
    let info = db.info()?;
    let status = db.subscriber(LANE)?.status()?;
    basin::costs(&mut row, variant, &rotation, count);
    drop(db);
    drop(pair);
    let expected = rotation.selected;
    drop(rotation.window);
    let twin = variant == Variant::Twin;
    let selected = if variant == Variant::Fairway {
        Selection::read(dir)?
    } else {
        basin::Window::recover(dir, twin)?.selected
    };
    ensure(gate.tip.n == count && selected == expected, BAD)?;
    if variant.catamaran() {
        row["dirty_peak"] = json!(usage.map_or(0, |u| u.peak_bytes()));
        row["local_recovery_us"] = json!(0);
        if twin {
            let at = Instant::now();
            let mut restored = catamaran::local(&source, base, &selected)?;
            row["local_recovery_us"] = json!(at.elapsed().as_micros());
            recovery::reconcile(&mut restored, base, info, status.clone(), &gate.replies)?;
        }
    }
    fs::remove_dir_all(&source)?;
    fs::remove_dir_all(dir.join("prefix"))?;
    crate::backup::sync_dir(dir)?;
    row["setup_us"] = json!(setup_us);
    row["change_bytes"] = json!(gate.bytes);
    row["witness_bytes"] = json!(gate.witness_bytes);
    row["head"] = json!(info.head);
    row["events"] = json!(info.events);
    row["logical"] = json!(info.logical_payload_bytes);
    row["pending"] = json!(status.pending_through);
    row["acked"] = json!(status.acknowledged);
    let result = recovery::rebuild(dir, base, count, &mut row, variant)
        .and_then(|mut db| recovery::reconcile(&mut db, base, info, status, &gate.replies));
    result.inspect_err(|e| eprintln!("{variant:?} recovery failure: {e}: {row}"))?;
    if variant != Variant::Fairway {
        ensure(basin::Window::recover(dir, twin)?.selected == selected, BAD)?;
        scratch::record(dir, "checked.json", &json!(selected));
    }
    Ok(row)
}

fn arm(root: &Path, index: usize, mode: Mode, plan: &str) -> Result<Value> {
    let report = if index == 0 {
        study::base(root)?
    } else {
        let prev = scratch::load(root, &format!("fairway-{}.json", index - 1));
        let expected: Report =
            serde_json::from_value(scratch::load(root, "base.json")).map_err(|_| BAD)?;
        ensure(
            prev["index"] == index - 1
                && prev["protocol"] == plan
                && prev["base"] == expected.sha256,
            BAD,
        )?;
        ensure(
            verify(&root.join("protected"), Default::default())? == expected,
            BAD,
        )?;
        expected
    };
    ensure(report.store.events == 100_000, BAD)?;
    let dir = root.join(format!("fairway-{index}"));
    let mut row = exercise(mode, root, &dir, &report, COUNT)?;
    ensure(row["head"] == 26536 && row["events"] == 103072, BAD)?;
    ensure(row["acked"] == 26535 && row["pending"] == 26536, BAD)?;
    row["index"] = json!(index);
    row["protocol"] = json!(plan);
    row["base"] = json!(report.sha256);
    row["scratch"] = json!(scratch::check_space(root));
    Ok(row)
}

#[test]
#[ignore = "requires a fresh completed release-only 100 GB load"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_FAIRWAY_ARM")
        .unwrap()
        .parse()
        .unwrap();
    let mode = *MODES.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"mode":format!("{mode:?}"),"protocol":plan
        }),
    );
    let mut row = arm(&root, index, mode, &plan).inspect_err(|error| {
        scratch::record(
            &root,
            &format!("failed-{index}.json"),
            &json!({
                "index":index,"error":error.to_string()
            }),
        );
    })?;
    ensure(row.to_string().len() < 8190, BAD)?;
    scratch::record(&root, &format!("fairway-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nFairway detail: {row}");
    Ok(())
}
