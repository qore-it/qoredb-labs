use std::env;
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::{Arm, CheckpointStore, JournalEncoding, OPTIONS, prepare, seed};

mod driver;
mod report;

use driver::Trace;

const STUDY: &str = "two_unit::checkpoint::write_study::group::paired_write_pressure";
const CHILD_MODE: &str = "QOREDB_GROUP_PRESSURE_CHILD_MODE";
const CHILD_ROOT: &str = "QOREDB_GROUP_PRESSURE_CHILD_ROOT";
const CHILD_COUNT: &str = "QOREDB_GROUP_PRESSURE_CHILD_COUNT";
const FULL: &str = "QOREDB_CHECKPOINT_GROUP_FULL";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Single,
    Pair,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Pair => "pair",
        }
    }
}

fn crash_run(root: &Path, mode: Mode, count: u64) -> Trace {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", STUDY, "--nocapture"])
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
    if let Ok(child_mode) = env::var(CHILD_MODE) {
        let mode = match child_mode.as_str() {
            "single" => Mode::Single,
            "pair" => Mode::Pair,
            _ => panic!("unknown group-pressure mode"),
        };
        let root = PathBuf::from(env::var_os(CHILD_ROOT).unwrap());
        let count = env::var(CHILD_COUNT).unwrap().parse().unwrap();
        let mut store = CheckpointStore::open(&root, OPTIONS).unwrap();
        store.set_journal_encoding(JournalEncoding::Lossless);
        let trace = driver::drive(&mut store, &root, mode, count);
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

    let full = env::var(FULL).as_deref() == Ok("1");
    if full && cfg!(debug_assertions) {
        panic!("group pressure requires a release build");
    }
    let (cold, count, repeats) = if full { (1024, 130, 3) } else { (8, 11, 1) };
    let tmp = tempfile::tempdir().unwrap();
    let seed_root = tmp.path().join("seed");
    let seeded = seed(&seed_root, cold);
    let modes = [Mode::Single, Mode::Pair];
    let mut findings = Vec::with_capacity(repeats);
    for repeat in 0..repeats {
        let roots = [
            tmp.path().join(format!("single-{repeat}")),
            tmp.path().join(format!("pair-{repeat}")),
        ];
        for root in &roots {
            prepare(Arm::Checkpoint, &seed_root, root, seeded);
        }
        let order = if repeat % 2 == 0 { [0, 1] } else { [1, 0] };
        let first = crash_run(&roots[order[0]], modes[order[0]], count);
        let second = crash_run(&roots[order[1]], modes[order[1]], count);
        let (single, paired) = if order[0] == 0 {
            (first, second)
        } else {
            (second, first)
        };
        let mut summaries = Vec::new();
        for (trace, root) in [(&single, &roots[0]), (&paired, &roots[1])] {
            let (summary, recovery) = report::verify(root, seeded, count, trace);
            println!(
                "group-pressure-evidence {}",
                serde_json::json!({
                    "pair": repeat + 1, "first": modes[order[0]], "full": full,
                    "cold_transactions": cold, "trace": trace, "recovery": recovery,
                })
            );
            summaries.push(summary);
        }
        findings.push(report::compare(repeat + 1, &summaries[0], &summaries[1]));
    }
    report::decide(&findings, full);
}
