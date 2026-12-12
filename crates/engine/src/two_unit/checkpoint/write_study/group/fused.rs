use std::env;
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::super::{Arm, OPTIONS, prepare, seed};
use super::{
    Mode,
    driver::{self, Trace, Writer},
};
use crate::StoreInfo;
use crate::two_unit::checkpoint::fused::FusedStore;
use crate::two_unit::checkpoint::{CheckpointStore, JournalEncoding};

mod assay;
mod contrast;
mod gate;

const TEST: &str = "two_unit::checkpoint::write_study::group::fused_write_pressure";
const CHILD_MODE: &str = "QOREDB_FUSED_PRESSURE_CHILD_MODE";
const CHILD_ROOT: &str = "QOREDB_FUSED_PRESSURE_CHILD_ROOT";
const CHILD_COUNT: &str = "QOREDB_FUSED_PRESSURE_CHILD_COUNT";
const FULL: &str = "QOREDB_CHECKPOINT_FUSED_FULL";

const COST_PAIRS: u64 = 16;
const COST_OFFERS: u64 = COST_PAIRS * 2;
const PACED_OFFERS: u64 = 130;
const SMOKE_OFFERS: u64 = 11;
const FULL_COLD: u64 = 1024;
const SMOKE_COLD: u64 = 8;
const PAIRS_REQUIRED: usize = 3;

/// Frozen admission and contrast for the one-publication fused lane.
///
/// Ordinary runs exercise the same crash and recovery safety as the timed
/// arms without time-gate assertions. Only `QOREDB_CHECKPOINT_FUSED_FULL=1`
/// in a release build may print a decision-bearing result.
pub(super) fn run() {
    if let Ok(child_mode) = env::var(CHILD_MODE) {
        child(&child_mode);
    }
    let full = env::var(FULL).as_deref() == Ok("1");
    if full && cfg!(debug_assertions) {
        panic!("the fused write-pressure study requires a release build");
    }
    let (cold, offers) = if full {
        (FULL_COLD, PACED_OFFERS)
    } else {
        (SMOKE_COLD, SMOKE_OFFERS)
    };
    let tmp = tempfile::tempdir().unwrap();
    let seed_root = tmp.path().join("seed");
    let seeded = seed(&seed_root, cold);
    if full && !assay::run(&seed_root, seeded, tmp.path(), cold) {
        return;
    }
    contrast::run(&seed_root, seeded, tmp.path(), cold, offers, full);
}

fn child(mode: &str) -> ! {
    let root = PathBuf::from(env::var_os(CHILD_ROOT).unwrap());
    let count: u64 = env::var(CHILD_COUNT).unwrap().parse().unwrap();
    let trace = match mode {
        "cost" => {
            let mut store = FusedStore::open(&root, OPTIONS).unwrap();
            let mut writer = Writer::Fused(&mut store);
            driver::drive_unpaced(&mut writer, &root, Mode::Fused, count)
        }
        "fused" => {
            let mut store = FusedStore::open(&root, OPTIONS).unwrap();
            let mut writer = Writer::Fused(&mut store);
            driver::drive(&mut writer, &root, Mode::Fused, count)
        }
        "bundle" => {
            let mut store = CheckpointStore::open(&root, OPTIONS).unwrap();
            store.set_journal_encoding(JournalEncoding::Lossless);
            let mut writer = Writer::Checkpoint(&mut store);
            driver::drive(&mut writer, &root, Mode::Bundle, count)
        }
        other => panic!("unknown fused write-pressure child mode: {other}"),
    };
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "fused-pressure-child {}",
        serde_json::to_string(&trace).unwrap()
    )
    .unwrap();
    out.flush().unwrap();
    // The writer remains live: neither store nor its catalog gets a clean close.
    std::process::abort();
}

fn crash_run(mode: &str, root: &Path, count: u64) -> Trace {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", TEST, "--nocapture"])
        .env(CHILD_MODE, mode)
        .env(CHILD_ROOT, root)
        .env(CHILD_COUNT, count.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.signal(),
        Some(6),
        "{mode} {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut reports = stdout.lines().filter_map(|line| {
        line.split_once("fused-pressure-child ")
            .map(|(_, json)| json)
    });
    let trace: Trace = serde_json::from_str(reports.next().expect("child trace")).unwrap();
    assert!(reports.next().is_none());
    trace
}

fn prepare_fused(seed_root: &Path, root: &Path, seeded: StoreInfo) {
    prepare(Arm::Fused, seed_root, root, seeded);
}
