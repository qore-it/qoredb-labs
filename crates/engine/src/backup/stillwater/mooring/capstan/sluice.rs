//! Matched restore pressure under the same protected publisher.
use super::super::super::scratch;
use super::super::{BAD, CACHE, digest, ensure};
use super::{
    Arm,
    pace::{Offers, Trace},
    study,
};
use crate::backup::{
    BackupOptions, Report,
    io::progress::{self, Progress},
    restore, verify,
};
use crate::{Result, Store};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/sluice-protocol.md"
));
pub(super) const MIN_PROGRESS: u64 = 3 << 30;
pub(super) const DEADLINE: Duration = Duration::from_secs(60);
pub(super) const MODES: [Mode; 6] = [
    Mode::Alone,
    Mode::Full,
    Mode::Paced,
    Mode::Paced,
    Mode::Full,
    Mode::Alone,
];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Mode {
    Alone,
    Full,
    Paced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Flush {
    End,
    Serial,
    Overlap,
}

pub(super) struct Copy {
    pub start: Instant,
    pub done: Instant,
    pub writes: Progress,
}

fn transfer(
    mode: Mode,
    package: &Path,
    dest: &Path,
    base: &Report,
    ready: mpsc::Receiver<Instant>,
) -> Result<Copy> {
    let allowed = ready
        .recv_timeout(Duration::from_secs(120))
        .map_err(|_| BAD)?;
    transfer_after(mode, package, dest, base, allowed, Flush::End)
}

pub(super) fn transfer_after(
    mode: Mode,
    package: &Path,
    dest: &Path,
    base: &Report,
    allowed: Instant,
    flush: Flush,
) -> Result<Copy> {
    let remaining = allowed.saturating_duration_since(Instant::now());
    if !remaining.is_zero() {
        thread::sleep(remaining);
    }
    let start = Instant::now();
    let run = || restore(package, dest, BackupOptions::default());
    ensure(flush == Flush::End || mode == Mode::Paced, BAD)?;
    let (result, writes) = match flush {
        Flush::End => progress::observe(base.physical_bytes, mode == Mode::Paced, run),
        Flush::Serial => progress::observe_stepped(base.physical_bytes, run),
        Flush::Overlap => progress::observe_overlap(base.physical_bytes, run),
    };
    let done = Instant::now();
    ensure(
        result? == *base && writes.total() == base.physical_bytes,
        BAD,
    )?;
    Ok(Copy {
        start,
        done,
        writes,
    })
}

fn joint(mode: Mode, foreground: bool, bytes: u64, elapsed: Duration) -> bool {
    mode != Mode::Alone && foreground && bytes >= MIN_PROGRESS && elapsed <= DEADLINE
}

#[test]
fn neither_idle_time_nor_late_progress_counts() {
    for mode in [Mode::Full, Mode::Paced] {
        assert!(joint(mode, true, MIN_PROGRESS, DEADLINE));
        assert!(!joint(mode, false, MIN_PROGRESS, DEADLINE));
        assert!(!joint(mode, true, MIN_PROGRESS - 1, DEADLINE));
        assert!(!joint(
            mode,
            true,
            MIN_PROGRESS,
            DEADLINE + Duration::from_nanos(1)
        ));
    }
    assert!(!joint(Mode::Alone, true, MIN_PROGRESS, DEADLINE));
}

pub(super) fn observations(mode: Mode, trace: &Trace, count: usize, copy: &Copy) -> Result<Value> {
    ensure(count.is_multiple_of(8), BAD)?;
    let (start, end) = trace.window();
    ensure(copy.start >= start && copy.writes.through(start) == 0, BAD)?;
    let bytes = copy.writes.through(end);
    let clock = trace.report(copy.start, copy.done);
    let foreground =
        clock["replies"] == count && clock["issued"] == count && clock["applied"] == count - 2;
    let mut bins = vec![];
    for k in 1..=8 {
        let due = k * count / 8;
        let (unissued, unanswered) = trace.queued(due);
        let boundary = start + (end - start) * k as u32 / 8;
        bins.push(json!([
            due,
            unissued,
            unanswered,
            copy.writes.through(boundary)
        ]));
    }
    ensure(
        bins[7][1] == clock["not_issued"] && bins[7][2] == clock["late"] && bins[7][3] == bytes,
        BAD,
    )?;
    if mode == Mode::Alone {
        ensure(
            bytes == 0 && copy.start >= end && clock["during_transfer"] == 0,
            BAD,
        )?;
    }
    Ok(json!({
        "mode":format!("{mode:?}"),"clock":clock,
        "foreground_met":foreground,
        "in_window_bytes":bytes,"copy_bytes":copy.writes.total(),
        "copy_start_ns":(copy.start-start).as_nanos(),"completion_ns":(copy.done-start).as_nanos(),
        "max_window_gap_us":copy.writes.gap(start,end).as_micros(),
        "checkpoints":bins
    }))
}

fn exercise(mode: Mode, root: &Path, dir: &Path, base: &Report, count: u64) -> Result<Value> {
    fs::create_dir(dir)?;
    let transfer_source = root.join("protected");
    let incoming = dir.join("incoming");
    let source = dir.join("source");
    let setup = Instant::now();
    ensure(
        restore(&transfer_source, &source, Default::default())? == *base,
        BAD,
    )?;
    let mut db = Store::open(&source, CACHE)?;
    ensure(db.info()? == base.store, BAD)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let (mut gate, pair) = Arm::Slots.init(dir, &base.sha256)?;
    let setup_us = setup.elapsed().as_micros();
    let (mut detail, info, status, partial) = thread::scope(|scope| -> Result<_> {
        let (start, ready) = mpsc::channel();
        let (input, target) = (&transfer_source, &incoming);
        let worker = scope.spawn(move || transfer(mode, input, target, base, ready));
        let offers = Offers {
            count,
            start: (mode != Mode::Alone).then(|| start.clone()),
            rotation: None,
        };
        let trace = match Arm::Slots.run(&mut db, old, offers, &mut gate, dir, pair.as_ref()) {
            Ok(trace) => trace,
            Err(error) => {
                drop(start);
                let transfer = worker.join().unwrap();
                eprintln!(
                    "Sluice stopped at {} protected replies, transfer completed: {}",
                    gate.tip.n,
                    transfer.is_ok()
                );
                return Err(error);
            }
        };
        // Keep post-run cleanup out of the last offer interval.
        let until_end = trace.window().1.saturating_duration_since(Instant::now());
        if !until_end.is_zero() {
            thread::sleep(until_end);
        }
        let info = db.info()?;
        let status = db.subscriber(super::super::LANE)?.status()?;
        ensure(gate.tip.n == count, BAD)?;
        scratch::record(dir, "retained.json", &json!(gate.tip));
        drop(db);
        fs::remove_dir_all(&source)?;
        let partial = study::partial_bytes(dir)?;
        if mode == Mode::Alone {
            start.send(trace.window().1).map_err(|_| BAD)?;
        }
        let copy = worker.join().unwrap()?;
        let mut detail = observations(mode, &trace, count as usize, &copy)?;
        detail["combined_met"] = json!(joint(
            mode,
            detail["foreground_met"] == true,
            copy.writes.through(trace.window().1),
            copy.done - trace.window().0,
        ));
        Ok((detail, info, status, partial))
    })?;
    drop(pair);
    detail["loss_partial"] = json!(partial);
    detail["loss_during_copy"] = json!(partial.is_some_and(|n| n > 0 && n < base.physical_bytes));
    detail["head"] = json!(info.head);
    detail["events"] = json!(info.events);
    detail["logical"] = json!(info.logical_payload_bytes);
    detail["pending"] = json!(status.pending_through);
    detail["acked"] = json!(status.acknowledged);
    detail["setup_us"] = json!(setup_us);
    detail["change_bytes"] = json!(gate.bytes);
    detail["witness_bytes"] = json!(gate.witness_bytes);
    if let Err(e) = study::reconcile(Arm::Slots, dir, base, &gate, info, status, &mut detail) {
        eprintln!("Sluice failed recovery: {detail}");
        return Err(e);
    }
    Ok(detail)
}

#[test]
fn all_modes_recover_the_same_logical_cut() -> Result<()> {
    use crate::{CommitRequest, Mutation, Operation};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![Mutation {
            entity: "key".into(),
            event_time: Some(9),
            operation: Operation::Put {
                payload: "one".into(),
            },
        }],
    })?;
    let info = db.info()?;
    drop(db);
    let base = super::super::provision(root, info)?;
    fs::remove_dir_all(&source)?;
    let mut rows = vec![];
    for mode in [Mode::Alone, Mode::Full, Mode::Paced] {
        let run = exercise(mode, root, &root.join(format!("{mode:?}")), &base, 24)?;
        assert_eq!(run["head"], 10);
        assert_eq!(run["events"], 19);
        assert_eq!(run["pending"], 10);
        assert_eq!(run["acked"], 9);
        assert_eq!(run["copy_bytes"], base.physical_bytes);
        assert_eq!(run["replayed"], 2);
        assert_eq!(run["clock"]["file_syncs"], 48);
        assert_eq!(run["clock"]["dir_syncs"], 0);
        rows.push(
            json!({"mode":run["mode"],"head":run["head"],"events":run["events"],
            "folds":run["clock"]["folds"],"replayed":run["replayed"]}),
        );
    }
    println!(
        "\nQOREDB_SLUICE {}",
        json!({
            "schema":"qoredb-labs/sluice/v1","protocol_sha256":digest(PLAN),"synthetic":true,
            "hardware_timing":false,"promotion":false,"qualification_evidence":false,
            "deployment_authorized":false,"modes":rows
        })
    );
    Ok(())
}

#[test]
#[ignore = "requires a fresh completed release-only 100 GB load"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_SLUICE_ARM").unwrap().parse().unwrap();
    let mode = *MODES.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "mode":format!("{mode:?}"),"index":index,"protocol":plan
        }),
    );
    let report = if index == 0 {
        study::base(&root)?
    } else {
        let previous = scratch::load(&root, &format!("sluice-{}.json", index - 1));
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
    let dir = root.join(format!("sluice-{index}"));
    let mut detail = exercise(mode, &root, &dir, &report, 512).inspect_err(|e| {
        scratch::record(
            &root,
            &format!("failed-{index}.json"),
            &json!({"index":index,"error":e.to_string()}),
        );
    })?;
    ensure(
        detail["head"] == scratch::COUNT + 192 && detail["events"] == scratch::COUNT * 4 + 384,
        BAD,
    )?;
    ensure(detail["logical"] == scratch::BYTES + 105789, BAD)?;
    detail["scratch"] = json!(scratch::check_space(&root));
    detail["protocol"] = json!(digest(PLAN));
    detail["index"] = json!(index);
    detail["base"] = json!(report.sha256);
    scratch::record(&root, &format!("sluice-{index}.json"), &detail);
    detail.as_object_mut().unwrap().remove("base");
    println!("\nSluice detail: {detail}");
    Ok(())
}
