//! Independent timeline, walk, flow and resolver evidence for one arm.
use super::super::super::contention::Timeline;
use super::super::super::lookout::Walk;
use super::super::super::overlap::Flow;
use super::super::{fairway, protocol, scratch};
use super::{ResolveMark, model, number};
use serde_json::Value;
use std::{fs, path::Path};

const SYNC_BYTES: u64 = 64 << 20;
const WALK_CAP: u64 = 4 << 20;
const FLOW_CAP: u64 = 16 << 20;
const RESOLVE_CAP: u64 = 1 << 20;
pub(super) const FLOW_METRICS: [&str; 8] = [
    "peak_unconfirmed",
    "overlapped_steps",
    "wait_ns",
    "drain_ns",
    "steps",
    "step_ns",
    "max_step_ns",
    "final_ns",
];

pub(in super::super) struct ArmData {
    pub index: usize,
    pub variant: &'static str,
    pub busy: bool,
    pub row: Value,
    pub timeline: Timeline,
    pub resolve: Vec<ResolveMark>,
}

pub(in super::super) fn verify(
    root: &Path,
    i: usize,
    plan: &str,
    row: Value,
    panel: &super::Panel,
) -> ArmData {
    let (variant, busy) = panel.order[i];
    let arm = root.join(format!("{}-{i}", panel.prefix));
    let path = arm.join("timeline.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=16 << 20).contains(&meta.len()));
    let bytes = fs::read(&path).unwrap();
    assert_eq!(row["timeline_sha256"], protocol(&bytes));
    let timeline: Timeline = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(timeline.protocol.as_str(), plan);
    assert_eq!(timeline.index, i);
    assert_eq!(timeline.mode, "Paced");
    assert_eq!(timeline.busy, busy);
    assert_eq!(timeline.sources.len(), 2560);
    assert_eq!(timeline.groups.len(), 2048);
    let report = timeline.analyze_convoy(&row).unwrap();
    assert_eq!(report, scratch::load(&arm, "pressure.json"));
    for key in [
        "credited",
        "low_entry",
        "stalls100",
        "stalls128",
        "sync_stalls",
    ] {
        assert_eq!(row[key], report[key], "pressure field {key}");
    }
    assert_eq!(row["coverage"], report["admissible"]);
    assert_eq!(report["slots"], 8192u64);
    if !busy {
        assert!(timeline.receipts.is_empty());
        assert_eq!(number(&report, "credited"), 0);
    }
    assert_eq!(
        number(&row, "entry_wait_us"),
        timeline.samples.first().unwrap().at_us.unsigned_abs()
    );
    assert_eq!(
        arm.join("load/sidecar").symlink_metadata().unwrap().len(),
        64 << 20
    );

    let path = arm.join("walk.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=WALK_CAP).contains(&meta.len()));
    let raw = fs::read(&path).unwrap();
    assert_eq!(row["walk_sha256"], protocol(&raw));
    let walk: Walk = serde_json::from_slice(&raw).unwrap();
    assert_eq!((walk.initial, walk.seed), (25_000, 64));
    assert_eq!(walk.lane, "Separate");
    assert_eq!(walk.commits.len(), 2112);
    assert_eq!(walk.warm_bytes, 99_744_000_000);
    assert_eq!(row["warm_ns"], walk.warm_ns);
    assert_eq!(row["warm_pages"], walk.warm_pages);
    assert_eq!(walk.pages.last().unwrap()[4], 27_112);
    assert_eq!(
        walk.steps.len() as u64,
        number(&row, "copy_bytes") / SYNC_BYTES
    );
    assert!(
        walk.steps
            .iter()
            .all(|step| step[2] <= timeline.receiver[0])
    );
    let mut stalls = 0u64;
    for &[a, b] in &timeline.sources {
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
    assert_eq!(number(&row, "step_stalls"), stalls);
    assert_eq!(
        number(&row, "longest_page_ns"),
        walk.pages.iter().map(|p| p[1] - p[0]).max().unwrap()
    );
    let audit = walk.analyze_convoy(&timeline.groups, &row).unwrap();
    assert_eq!(audit, row["audit"]);
    let met = row["headroom_met"] == true
        && audit["audit_met"] == true
        && number(&audit, "occupancy_ns") + number(&row, "notify_ns") <= fairway::SERVICE_BUDGET_NS;
    assert_eq!(row["reserve_with_audit"], met);

    let path = arm.join("flow.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=FLOW_CAP).contains(&meta.len()));
    let raw = fs::read(&path).unwrap();
    assert_eq!(row["flow_sha256"], protocol(&raw));
    let flow: Flow = serde_json::from_slice(&raw).unwrap();
    assert_eq!(flow.policy, "Overlap");
    let report = flow.analyze(&walk.steps, timeline.receiver, &row).unwrap();
    assert_eq!(report, row["flow"]);
    for key in FLOW_METRICS {
        assert!(
            report.get(key).and_then(Value::as_u64).is_some(),
            "missing flow metric {key}"
        );
    }
    let final_start = timeline.receiver[0];
    assert!(
        flow.writes.iter().all(|write| write[1] <= final_start),
        "write after final sync"
    );
    assert!(
        flow.waits.iter().all(|wait| wait[2] <= final_start),
        "wait after final sync"
    );

    let path = arm.join("resolve.json");
    let meta = path.symlink_metadata().unwrap();
    assert!(meta.is_file() && (1..=RESOLVE_CAP).contains(&meta.len()));
    let raw = fs::read(&path).unwrap();
    assert_eq!(row["resolve_sha256"], protocol(&raw));
    let resolve: Vec<ResolveMark> = serde_json::from_slice(&raw).unwrap();
    assert_eq!(resolve.len(), model::BLOCKS as usize);
    let mut accepted = 0u64;
    let mut conflicts = 0u64;
    for (b, &(block, mask, start, end, lanes)) in resolve.iter().enumerate() {
        let block_index = b as u64;
        assert_eq!(block, block_index);
        assert_eq!(mask, model::expected_mask(block_index));
        assert!(start <= end, "resolve block {block_index}");
        let source = timeline.sources[5 * b];
        if variant != "Four" {
            assert!(lanes.windows(2).all(|pair| pair[0][1] <= pair[1][0]));
        }
        assert!(
            source[0] <= start && end <= source[1],
            "resolve block {block_index} outside first source interval"
        );
        for lane in lanes {
            assert!(
                start <= lane[0] && lane[0] <= lane[1] && lane[1] <= end,
                "lane mark outside resolution block {block_index}"
            );
        }
        let bits = mask.count_ones() as u64;
        accepted += bits;
        conflicts += 4 - bits;
    }
    assert_eq!((accepted, conflicts), (1600, 448));
    ArmData {
        index: i,
        variant,
        busy,
        row,
        timeline,
        resolve,
    }
}
