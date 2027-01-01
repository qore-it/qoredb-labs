//! Recompute the paired verdict from all live cursors, not a post-drain count.
use super::super::lookout::Walk;
use super::{
    basin, crosswind,
    fairway::{self, LedgerArm, LedgerSpec, SERVICE_BUDGET_NS},
    protocol, scratch,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/lookout-protocol.md");
const LANES: [&str; 8] = [
    "Inline", "Separate", "Separate", "Inline", "Inline", "Separate", "Separate", "Inline",
];
const BUSY: [bool; 8] = [false, false, true, true, true, true, false, false];
const MATCHED: [(usize, usize); 4] = [(0, 1), (3, 2), (4, 5), (7, 6)];

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap()
}

fn verify(dir: &Path, i: usize) -> Value {
    let (row, trace) = crosswind::load_host(dir, i, "lookout", PLAN, "Paced", BUSY[i]);
    assert_eq!(row["lane"], LANES[i]);
    let path = dir.join(format!("lookout-{i}/walk.json"));
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=4 << 20).contains(&meta.len()));
    let raw = fs::read(path).unwrap();
    assert_eq!(row["walk_sha256"], protocol(&raw));
    let walk: Walk = serde_json::from_slice(&raw).unwrap();
    assert_eq!((walk.initial, walk.seed), (25_000, 64));
    assert_eq!(walk.lane, LANES[i]);
    assert_eq!(walk.commits.len(), 1536);
    assert_eq!(walk.warm_bytes, 99_744_000_000);
    assert_eq!(row["warm_ns"], walk.warm_ns);
    assert_eq!(row["warm_pages"], walk.warm_pages);
    assert_eq!(row["entry_wait_us"], trace.samples[0].at_us.unsigned_abs());
    assert_eq!(walk.pages.last().unwrap()[4], 26_536);
    assert_eq!(
        walk.steps.len() as u64,
        number(&row["copy_bytes"]) / (64 << 20)
    );
    assert!(walk.steps.last().unwrap()[2] <= trace.receiver[0]);
    let mut stalls = 0;
    for &[a, b] in &trace.sources {
        if b - a < 100_000_000 {
            continue;
        }
        let idx = walk.steps.partition_point(|s| s[2] <= a);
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
    let audit = walk.analyze(&trace.groups, &row).unwrap();
    assert_eq!(audit, row["audit"]);
    let met = row["headroom_met"] == true
        && audit["audit_met"] == true
        && number(&audit["occupancy_ns"]) + number(&row["notify_ns"]) <= SERVICE_BUDGET_NS;
    assert_eq!(row["reserve_with_audit"], met);
    row
}

fn verdict(rows: &[Value]) -> Value {
    assert_eq!(rows.len(), 8);
    let mut admitted = 0;
    let mut gains = 0;
    let mut raw_gains = 0;
    for (a, b) in MATCHED {
        let (inline, separate) = (&rows[a], &rows[b]);
        assert_eq!(inline["lane"], "Inline");
        assert_eq!(separate["lane"], "Separate");
        assert_eq!(inline["busy"], separate["busy"]);
        let gain = number(&separate["clock"]["scheduled_p99_us"]) as u128 * 5
            <= number(&inline["clock"]["scheduled_p99_us"]) as u128 * 4;
        raw_gains += usize::from(gain);
        let eligible = [inline, separate].iter().all(|r| {
            r["coverage"] == true
                && r["low_entry"] == true
                && r["foreground_met"] == true
                && r["audit"]["audit_met"] == true
        }) && number(&separate["audit"]["end_debt"])
            <= number(&inline["audit"]["end_debt"]);
        admitted += usize::from(eligible);
        gains += usize::from(eligible && gain);
    }
    json!({"admitted_pairs":admitted,"raw_gains":raw_gains,"admitted_gains":gains,
        "placement_gain":gains==4,
        "all_reserve":admitted==4 && rows.iter().all(|r|r["reserve_with_audit"]==true)})
}

pub(super) fn audit() {
    let dir = scratch::directory();
    let rows: Vec<_> = (0..8).map(|i| verify(&dir, i)).collect();
    let assessment = verdict(&rows);
    let arms: [LedgerArm; 8] = std::array::from_fn(|i| LedgerArm {
        mode: "Paced",
        busy: Some(BUSY[i]),
        basin: Some(basin::basin_arm("Pair")),
    });
    fairway::audit_ledgers(&LedgerSpec {
        label: "Lookout",
        prefix: "lookout",
        plan: PLAN,
        schema: "qoredb-labs/lookout-scale/v1",
        audit_file: "lookout-audit.json",
        scale_marker: "QOREDB_LOOKOUT_SCALE",
        arms: &arms,
        paired: &[],
    });
    println!("Lookout comparisons: {assessment}");
}

#[test]
fn a_fast_but_unverified_or_late_pair_cannot_win() {
    let mut rows: Vec<_> = (0..8)
        .map(|i| {
            json!({
                "lane":LANES[i],"busy":BUSY[i],"coverage":true,"low_entry":true,
                "clock":{"scheduled_p99_us":if LANES[i]=="Inline"{100}else{80}},
                "audit":{"end_debt":0,"audit_met":true},
                "reserve_with_audit":true,"foreground_met":true
            })
        })
        .collect();
    assert_eq!(verdict(&rows)["placement_gain"], true);
    for key in ["low_entry", "coverage", "foreground_met"] {
        rows[0][key] = json!(false);
        assert_eq!(verdict(&rows)["admitted_pairs"], 3);
        rows[0][key] = json!(true);
    }
    rows[1]["audit"]["end_debt"] = json!(1);
    assert_eq!(verdict(&rows)["placement_gain"], false);
    rows[1]["audit"]["end_debt"] = json!(0);
    rows[3]["audit"]["audit_met"] = json!(false);
    assert_eq!(verdict(&rows)["placement_gain"], false);
    rows[3]["audit"]["audit_met"] = json!(true);
    rows[6]["clock"]["scheduled_p99_us"] = json!(81);
    assert_eq!(verdict(&rows)["placement_gain"], false);
    assert_eq!(verdict(&rows)["admitted_pairs"], 4);
}
