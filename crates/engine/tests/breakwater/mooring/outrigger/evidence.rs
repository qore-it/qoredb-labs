//! Host, walk, live-audit and receiver-flow bindings for one arm.
use super::super::super::contention::Timeline;
use super::super::super::lookout::Walk;
use super::super::super::overlap::Flow;
use super::super::{crosswind, fairway, protocol, scratch};
use super::{BUSY, PLAN, mode, number};
use serde_json::Value;
use std::{fs, path::Path};

const SYNC_BYTES: u64 = 64 * 1024 * 1024;
const WALK_CAP: u64 = 4 << 20;
const FLOW_CAP: u64 = 16 << 20;
const FLOW_METRICS: [&str; 8] = [
    "peak_unconfirmed",
    "overlapped_steps",
    "wait_ns",
    "drain_ns",
    "steps",
    "step_ns",
    "max_step_ns",
    "final_ns",
];

pub(super) fn verify(dir: &Path, i: usize) -> Value {
    let policy = super::POLICIES[i];
    let busy = BUSY[i];
    let mode = mode(policy);
    let arm = dir.join(format!("outrigger-{i}"));
    let (run, trace) = crosswind::load_host(dir, i, "outrigger", PLAN, mode, busy);
    assert_eq!(run["policy"], policy);
    assert_eq!(run["lane"], "Separate");
    let base = scratch::load(dir, "base.json");
    let replacement = arm.join("replacement");
    let manifest = scratch::load(&replacement, "manifest.json");
    assert_eq!(
        manifest,
        serde_json::json!({
            "format":"qoredb-backup","version":1,"store":base["store"],
            "file":{"name":"store.qdb","physical_bytes":base["physical_bytes"],"sha256":base["sha256"]}
        })
    );
    assert_eq!(run["kept_payload"], policy != "Deferred");
    if policy == "Deferred" {
        assert_eq!(
            replacement
                .join("store.qdb")
                .symlink_metadata()
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
    }
    let walk = verify_walk(&arm, &run, &trace, policy);
    verify_flow(&arm, &run, &trace, &walk, policy);
    run
}

fn verify_walk(arm: &Path, row: &Value, trace: &Timeline, policy: &str) -> Walk {
    let path = arm.join("walk.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=WALK_CAP).contains(&meta.len()));
    let raw = fs::read(path).unwrap();
    assert_eq!(row["walk_sha256"], protocol(&raw));
    let walk: Walk = serde_json::from_slice(&raw).unwrap();
    assert_eq!((walk.initial, walk.seed), (25_000, 64));
    assert_eq!(walk.lane, "Separate");
    assert_eq!(walk.commits.len(), 1536);
    assert_eq!(walk.warm_bytes, 99_744_000_000);
    assert_eq!(row["warm_ns"], walk.warm_ns);
    assert_eq!(row["warm_pages"], walk.warm_pages);
    assert_eq!(
        row["entry_wait_us"],
        trace.samples.first().unwrap().at_us.unsigned_abs()
    );
    assert_eq!(walk.pages.last().unwrap()[4], 26_536);
    let periodic = matches!(policy, "Serial" | "Overlap");
    let expected_steps = if periodic {
        number(row, "copy_bytes") / SYNC_BYTES
    } else {
        0
    };
    assert_eq!(walk.steps.len() as u64, expected_steps);
    assert!(walk.steps.iter().all(|step| step[2] <= trace.receiver[0]));
    let mut stalls = 0;
    for &[a, b] in &trace.sources {
        if b - a < 100_000_000 {
            continue;
        }
        let idx = walk.steps.partition_point(|step| step[2] <= a);
        if let Some(step) = walk.steps.get(idx)
            && step[1] < b
        {
            stalls += 1;
        }
    }
    assert_eq!(row["step_stalls"], stalls);
    assert_eq!(
        row["longest_page_ns"],
        walk.pages.iter().map(|p| p[1] - p[0]).max().unwrap()
    );
    let audit = walk.analyze_for(&trace.groups, row, periodic).unwrap();
    assert_eq!(audit, row["audit"]);
    let met = row["headroom_met"] == true
        && audit["audit_met"] == true
        && number(&audit, "occupancy_ns") + number(row, "notify_ns") <= fairway::SERVICE_BUDGET_NS;
    assert_eq!(row["reserve_with_audit"], met);
    walk
}

fn verify_flow(arm: &Path, row: &Value, trace: &Timeline, walk: &Walk, policy: &str) {
    let path = arm.join("flow.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=FLOW_CAP).contains(&meta.len()));
    let raw = fs::read(path).unwrap();
    assert_eq!(row["flow_sha256"], protocol(&raw));
    let flow: Flow = serde_json::from_slice(&raw).unwrap();
    assert_eq!(flow.policy, policy);
    let report = flow.analyze(&walk.steps, trace.receiver, row).unwrap();
    assert_eq!(report, row["flow"]);
    for key in FLOW_METRICS {
        assert!(
            report.get(key).and_then(Value::as_u64).is_some(),
            "missing flow metric {key}"
        );
    }
    // Pending writes and waits must be joined before the final data sync starts.
    let final_start = trace.receiver[0];
    assert!(
        flow.writes.iter().all(|write| write[1] <= final_start),
        "write after final sync"
    );
    assert!(
        flow.waits.iter().all(|wait| wait[2] <= final_start),
        "wait after final sync"
    );
}
