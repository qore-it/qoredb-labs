use std::env;
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::{Arm, CheckpointStore, JournalEncoding, OPTIONS, prepare, seed};

mod driver;
mod fused;
mod report;

use driver::Trace;

const CHILD_MODE: &str = "QOREDB_GROUP_PRESSURE_CHILD_MODE";
const CHILD_ROOT: &str = "QOREDB_GROUP_PRESSURE_CHILD_ROOT";
const CHILD_COUNT: &str = "QOREDB_GROUP_PRESSURE_CHILD_COUNT";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Single,
    Pair,
    Bundle,
    Fused,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Pair => "pair",
            Self::Bundle => "bundle",
            Self::Fused => "fused",
        }
    }

    fn pairs(self) -> bool {
        self != Self::Single
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contrast {
    Root,
    Journal,
}

impl Contrast {
    fn modes(self) -> [Mode; 2] {
        match self {
            Self::Root => [Mode::Single, Mode::Pair],
            Self::Journal => [Mode::Pair, Mode::Bundle],
        }
    }

    fn test(self) -> &'static str {
        match self {
            Self::Root => "two_unit::checkpoint::write_study::group::paired_write_pressure",
            Self::Journal => "two_unit::checkpoint::write_study::group::bundled_journal_pressure",
        }
    }

    fn full_var(self) -> &'static str {
        match self {
            Self::Root => "QOREDB_CHECKPOINT_GROUP_FULL",
            Self::Journal => "QOREDB_CHECKPOINT_BUNDLE_FULL",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Root => "group-pressure",
            Self::Journal => "bundle-pressure",
        }
    }
}

fn crash_run(contrast: Contrast, root: &Path, mode: Mode, count: u64) -> Trace {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", contrast.test(), "--nocapture"])
        .env(CHILD_MODE, mode.name())
        .env(CHILD_ROOT, root)
        .env(CHILD_COUNT, count.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.signal(),
        Some(6),
        "{} {stdout}\n{}",
        mode.name(),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut reports = stdout.lines().filter_map(|line| {
        line.split_once("group-pressure-child ")
            .map(|(_, json)| json)
    });
    let trace: Trace = serde_json::from_str(reports.next().expect("child trace")).unwrap();
    assert!(reports.next().is_none());
    assert_eq!(trace.mode, mode);
    trace
}

#[test]
fn paired_write_pressure() {
    run(Contrast::Root);
}

#[test]
fn bundled_journal_pressure() {
    run(Contrast::Journal);
}

#[test]
fn fused_write_pressure() {
    fused::run();
}

fn run(contrast: Contrast) {
    let modes = contrast.modes();
    if let Ok(child_mode) = env::var(CHILD_MODE) {
        let mode = modes
            .into_iter()
            .find(|mode| mode.name() == child_mode)
            .expect("invalid mode");
        let root = PathBuf::from(env::var_os(CHILD_ROOT).unwrap());
        let count = env::var(CHILD_COUNT).unwrap().parse().unwrap();
        let mut store = CheckpointStore::open(&root, OPTIONS).unwrap();
        store.set_journal_encoding(JournalEncoding::Lossless);
        let mut writer = driver::Writer::Checkpoint(&mut store);
        let trace = driver::drive(&mut writer, &root, mode, count);
        assert_eq!(trace.offered, count);
        let mut out = io::stdout().lock();
        writeln!(
            out,
            "group-pressure-child {}",
            serde_json::to_string(&trace).unwrap()
        )
        .unwrap();
        out.flush().unwrap();
        std::process::abort();
    }

    let full = env::var(contrast.full_var()).as_deref() == Ok("1");
    if full && cfg!(debug_assertions) {
        panic!("group pressure requires a release build");
    }
    let (cold, count, repeats) = if full { (1024, 130, 3) } else { (8, 11, 1) };
    let tmp = tempfile::tempdir().unwrap();
    let seed_root = tmp.path().join("seed");
    let seeded = seed(&seed_root, cold);
    let mut findings = Vec::with_capacity(repeats);
    for repeat in 0..repeats {
        let roots = [
            tmp.path().join(format!("{}-{repeat}", modes[0].name())),
            tmp.path().join(format!("{}-{repeat}", modes[1].name())),
        ];
        for root in &roots {
            prepare(Arm::Checkpoint, &seed_root, root, seeded);
        }
        let order = if repeat % 2 == 0 { [0, 1] } else { [1, 0] };
        let first = crash_run(contrast, &roots[order[0]], modes[order[0]], count);
        let second = crash_run(contrast, &roots[order[1]], modes[order[1]], count);
        let (control, candidate) = if order[0] == 0 {
            (first, second)
        } else {
            (second, first)
        };
        let mut summaries = Vec::new();
        for (trace, root) in [(&control, &roots[0]), (&candidate, &roots[1])] {
            let (summary, recovery) = report::verify(root, seeded, count, trace);
            println!(
                "{}-evidence {}",
                contrast.tag(),
                serde_json::json!({
                    "pair": repeat + 1, "first": modes[order[0]], "full": full,
                    "cold_transactions": cold, "trace": trace, "recovery": recovery,
                })
            );
            summaries.push(summary);
        }
        findings.push(report::compare(
            contrast,
            repeat + 1,
            &summaries[0],
            &summaries[1],
        ));
    }
    report::decide(contrast, &findings, full);
}
