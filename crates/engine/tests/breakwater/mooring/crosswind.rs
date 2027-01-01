use super::super::contention::Timeline;
use super::{
    basin,
    fairway::{self, LedgerArm, LedgerSpec},
    protocol, scratch,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/crosswind-protocol.md");
const MODES: [&str; 8] = [
    "Alone", "Alone", "Paced", "Paced", "Paced", "Paced", "Alone", "Alone",
];
const BUSY: [bool; 8] = [false, true, true, false, false, true, true, false];
const PAIRS: [(usize, usize); 4] = [(0, 1), (3, 2), (4, 5), (7, 6)];

fn verify_host(root: &Path, i: usize) -> Value {
    load_host(root, i, "crosswind", PLAN, MODES[i], BUSY[i]).0
}

pub(super) fn load_host(
    root: &Path,
    i: usize,
    prefix: &str,
    plan: &[u8],
    mode: &str,
    busy: bool,
) -> (Value, Timeline) {
    let arm = root.join(format!("{prefix}-{i}"));
    let run = scratch::load(root, &format!("{prefix}-{i}.json"));
    let path = arm.join("timeline.json");
    let m = path.symlink_metadata().unwrap();
    assert!(m.is_file() && (1..=16 << 20).contains(&m.len()));
    let bytes = fs::read(path).unwrap();
    assert_eq!(run["timeline_sha256"], protocol(&bytes));
    let data: Timeline = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data.index, i);
    assert_eq!(data.mode, mode);
    assert_eq!(data.busy, busy);
    assert_eq!(data.protocol, protocol(plan));
    assert_eq!(data.sources.len(), 4096);
    assert_eq!(data.groups.len(), 2560);
    let report = data.analyze(&run).unwrap();
    assert_eq!(report, scratch::load(&arm, "pressure.json"));
    for key in [
        "credited",
        "low_entry",
        "stalls100",
        "stalls128",
        "sync_stalls",
    ] {
        assert_eq!(run[key], report[key]);
    }
    assert_eq!(run["coverage"], report["admissible"]);
    if !busy {
        assert!(data.receipts.is_empty());
    }
    if mode == "Alone" {
        assert_eq!(report["sync_stalls"], 0);
        assert_eq!(report["source_in_sync_ns"], 0);
    }
    assert_eq!(
        arm.join("load/sidecar").symlink_metadata().unwrap().len(),
        64 << 20
    );
    (run, data)
}

fn assessment(rows: &[Value]) -> Value {
    assert_eq!(rows.len(), 8);
    let mut admitted = 0;
    let mut higher = 0;
    let mut low = 0;
    for (off, on) in PAIRS {
        let (a, b) = (&rows[off], &rows[on]);
        assert_eq!(a["mode"], b["mode"]);
        assert!(a["busy"] == false && b["busy"] == true);
        if a["coverage"] == true && b["coverage"] == true {
            admitted += 1;
            low += usize::from(a["low_entry"] == true && b["low_entry"] == true);
            let worse = b["clock"]["scheduled_p99_us"].as_u64().unwrap()
                > a["clock"]["scheduled_p99_us"].as_u64().unwrap()
                && b["stalls100"].as_u64().unwrap() > a["stalls100"].as_u64().unwrap();
            higher += usize::from(worse);
        }
    }
    json!({"admitted_pairs":admitted,"joint_increases":higher,"low_entry_pairs":low,
        "repeatable_local_effect":admitted==4 && higher>=3,
        "low_entry_coverage":low==4,
        "all_paced_reserve":admitted==4 && rows[2..6].iter().all(|v|v["headroom_met"]==true)})
}

pub(super) fn audit() {
    let dir = scratch::directory();
    let rows: Vec<_> = (0..8).map(|i| verify_host(&dir, i)).collect();
    let arms: [LedgerArm; 8] = std::array::from_fn(|i| LedgerArm {
        mode: MODES[i],
        busy: Some(BUSY[i]),
        basin: Some(basin::basin_arm("Pair")),
    });
    fairway::audit_ledgers(&LedgerSpec {
        label: "Crosswind",
        prefix: "crosswind",
        plan: PLAN,
        schema: "qoredb-labs/crosswind-scale/v1",
        audit_file: "crosswind-audit.json",
        scale_marker: "QOREDB_CROSSWIND_SCALE",
        arms: &arms,
        paired: &[],
    });
    println!("Crosswind comparisons: {}", assessment(&rows));
}

#[test]
fn no_pooled_or_partial_condition_can_earn_a_pass() {
    let mut rows: Vec<_> = (0..8)
        .map(|i| {
            json!({
                "busy":BUSY[i],"mode":MODES[i],"low_entry":true,"coverage":true,
                "clock":{"scheduled_p99_us":if BUSY[i]{500}else{50}},
                "stalls100":if BUSY[i]{2}else{1},"headroom_met":true,
            })
        })
        .collect();
    rows[1]["stalls100"] = json!(1);
    let valid = assessment(&rows);
    assert_eq!(valid["joint_increases"], 3);
    assert_eq!(valid["repeatable_local_effect"], true);
    rows[3]["low_entry"] = json!(false);
    assert_eq!(assessment(&rows)["low_entry_coverage"], false);
    rows[2]["headroom_met"] = json!(false);
    assert_eq!(assessment(&rows)["all_paced_reserve"], false);
    rows[1]["coverage"] = json!(false);
    assert_eq!(assessment(&rows)["repeatable_local_effect"], false);
    rows[1]["coverage"] = json!(true);
    rows[5]["clock"]["scheduled_p99_us"] = json!(50);
    assert_eq!(assessment(&rows)["joint_increases"], 2);
    assert_eq!(assessment(&rows)["repeatable_local_effect"], false);
}
